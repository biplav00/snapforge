use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, Bounds, Pixels, Point, RenderImage, Size};
use gpui_kit::base::input::TextareaState;
use image::RgbaImage;
use snapforge_draw::{Annotation, Shape};
use snapforge_storage::config::AppConfig;

use super::Area;
use super::drawing::Drawing;
use super::finish::Goal;
use super::picture::compose;
use super::shortcuts::Shortcuts;
use super::tools::{Pen, TEXT_SIZE};

#[derive(Clone)]
pub struct Screen {
    pub image: Arc<RenderImage>,
    pub size: Size<Pixels>,
    pub scale: f32,
    pub display: usize,
}

impl Screen {
    pub fn new(image: Arc<RenderImage>, size: Size<Pixels>, display: usize) -> Self {
        let scale = image.size(0).width.0 as f32 / size.width.as_f32();
        Self {
            image,
            size,
            scale,
            display,
        }
    }
}

pub struct Session {
    pub config: AppConfig,
    pub shortcuts: Rc<Shortcuts>,
    pub selection: Option<Selection>,
    pub writing: Option<Writing>,
    pub bar_moved: Point<Pixels>,
    pub style_open: bool,
    pub records: bool,
    pub busy: Option<Goal>,
    pub failure: Option<(Goal, String)>,
}

pub struct Selection {
    pub screen: Screen,
    pub region: Bounds<Pixels>,
    pub drawing: Drawing,
}

pub struct Writing {
    pub text: gpui::Entity<TextareaState>,
    pub at: Point<Pixels>,
    pub step: Option<usize>,
}

impl Session {
    pub fn new(config: AppConfig, area: Area) -> Self {
        Self {
            shortcuts: Rc::new(Shortcuts::new(&config)),
            config,
            selection: None,
            writing: None,
            bar_moved: Point::default(),
            style_open: false,
            records: area == Area::Record,
            busy: None,
            failure: None,
        }
    }

    pub fn finish_text(&mut self, pen: Pen, cx: &App) {
        let (Some(writing), Some(selection)) = (self.writing.take(), &mut self.selection) else {
            return;
        };
        let text = writing.text.read(cx).value().to_string();
        let scale = selection.screen.scale;
        let Some(index) = writing.step else {
            if !text.trim().is_empty() {
                let shape = Shape::Text {
                    at: to_draw(writing.at),
                    text,
                    size: TEXT_SIZE,
                };
                selection.drawing.add(pen.annotation(shape), scale);
            }
            return;
        };
        let mut annotation = selection.drawing.items()[index].annotation.clone();
        if let Shape::Step { label, .. } = &mut annotation.shape
            && *label != text
        {
            *label = text;
            selection.drawing.replace(index, annotation, scale);
        }
    }
}

impl Selection {
    pub fn picture(&self) -> impl FnOnce() -> Option<RgbaImage> + Send + use<> {
        let (screen, region) = (self.screen.clone(), self.region);
        let annotations: Vec<Annotation> = self.drawing.annotations();
        move || compose(&screen.image, region, &annotations, screen.scale)
    }
}

pub fn to_draw(at: Point<Pixels>) -> snapforge_draw::Point {
    snapforge_draw::Point {
        x: at.x.as_f32(),
        y: at.y.as_f32(),
    }
}
