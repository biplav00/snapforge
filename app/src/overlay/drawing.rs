use std::rc::Rc;

use snapforge_draw::{Annotation, Point, Shape};

use super::picture::{Layer, layer};

const MOST_UNDOS: usize = 50;
const STEP_CLICK_MARGIN: f32 = 4.;

pub struct Item {
    pub annotation: Annotation,
    pub layer: Layer,
}

type Items = Vec<Rc<Item>>;

#[derive(Default)]
pub struct Drawing {
    items: Items,
    undos: Vec<Items>,
    redos: Vec<Items>,
}

impl Drawing {
    pub fn items(&self) -> &[Rc<Item>] {
        &self.items
    }

    pub fn annotations(&self) -> Vec<Annotation> {
        self.items.iter().map(|i| i.annotation.clone()).collect()
    }

    pub fn add(&mut self, annotation: Annotation, scale: f32) {
        self.put(None, annotation, scale);
    }

    pub fn replace(&mut self, index: usize, annotation: Annotation, scale: f32) {
        self.put(Some(index), annotation, scale);
    }

    fn put(&mut self, index: Option<usize>, annotation: Annotation, scale: f32) {
        let Some(layer) = layer(&annotation, scale) else {
            return;
        };
        if self.undos.len() == MOST_UNDOS {
            self.undos.remove(0);
        }
        self.undos.push(self.items.clone());
        self.redos.clear();
        let item = Rc::new(Item { annotation, layer });
        match index {
            Some(index) => self.items[index] = item,
            None => self.items.push(item),
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undos.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redos.is_empty()
    }

    pub fn undo(&mut self) {
        if let Some(items) = self.undos.pop() {
            self.redos.push(std::mem::replace(&mut self.items, items));
        }
    }

    pub fn redo(&mut self) {
        if let Some(items) = self.redos.pop() {
            self.undos.push(std::mem::replace(&mut self.items, items));
        }
    }

    pub fn next_step(&self) -> u32 {
        let numbers = self.items.iter().map(|i| match i.annotation.shape {
            Shape::Step { number, .. } => number,
            _ => 0,
        });
        numbers.max().unwrap_or(0) + 1
    }

    pub fn step_at(&self, pointer: Point) -> Option<usize> {
        self.items.iter().position(|item| {
            let Shape::Step { at, .. } = item.annotation.shape else {
                return false;
            };
            let radius = snapforge_draw::step_radius(item.annotation.width);
            (pointer.x - at.x).hypot(pointer.y - at.y) <= radius + STEP_CLICK_MARGIN
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(drawing: &Drawing, x: f32) -> Annotation {
        Annotation {
            shape: Shape::Step {
                at: Point { x, y: 50. },
                number: drawing.next_step(),
                label: String::new(),
            },
            color: [255, 0, 0, 255],
            width: 2.,
        }
    }

    fn numbers(drawing: &Drawing) -> Vec<u32> {
        let numbers = drawing.items().iter().map(|i| match i.annotation.shape {
            Shape::Step { number, .. } => number,
            _ => 0,
        });
        numbers.collect()
    }

    fn three_steps() -> Drawing {
        let mut drawing = Drawing::default();
        for x in [50., 100., 150.] {
            drawing.add(step(&drawing, x), 1.);
        }
        drawing
    }

    #[test]
    fn step_numbers_follow_undo_and_redo() {
        let mut drawing = three_steps();
        assert_eq!(numbers(&drawing), [1, 2, 3]);
        drawing.undo();
        drawing.undo();
        assert_eq!(drawing.next_step(), 2);
        drawing.redo();
        assert_eq!(drawing.next_step(), 3);
        drawing.add(step(&drawing, 200.), 1.);
        assert_eq!(numbers(&drawing), [1, 2, 3]);
        assert!(!drawing.can_redo(), "drawing again must drop the redos");
    }

    #[test]
    fn a_changed_label_is_one_undo() {
        let mut drawing = three_steps();
        let mut changed = drawing.items()[1].annotation.clone();
        if let Shape::Step { label, .. } = &mut changed.shape {
            *label = "Here".into();
        }
        drawing.replace(1, changed.clone(), 1.);
        assert_eq!(numbers(&drawing), [1, 2, 3]);
        assert_eq!(drawing.items()[1].annotation, changed);
        drawing.undo();
        assert_ne!(drawing.items()[1].annotation, changed);
        assert_eq!(numbers(&drawing), [1, 2, 3]);
    }

    #[test]
    fn a_step_is_hit_on_its_circle_and_just_around_it() {
        let drawing = three_steps();
        assert_eq!(drawing.step_at(Point { x: 118., y: 50. }), Some(1));
        assert_eq!(drawing.step_at(Point { x: 118.5, y: 50. }), None);
    }

    #[test]
    fn only_the_last_fifty_changes_can_be_undone() {
        let mut drawing = Drawing::default();
        for _ in 0..60 {
            drawing.add(step(&drawing, 50.), 1.);
        }
        while drawing.can_undo() {
            drawing.undo();
        }
        assert_eq!(drawing.items().len(), 10);
        drawing.undo();
        assert_eq!(drawing.items().len(), 10);
    }
}
