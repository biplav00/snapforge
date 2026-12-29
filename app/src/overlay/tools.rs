use gpui::Global;
use snapforge_draw::{Annotation, Point, Shape};

pub const COLORS: [(&str, [u8; 3]); 8] = [
    ("Red", [0xff, 0x00, 0x00]),
    ("Blue", [0x4a, 0x9e, 0xff]),
    ("Green", [0x00, 0xcc, 0x00]),
    ("Yellow", [0xff, 0xcc, 0x00]),
    ("Orange", [0xff, 0x66, 0x00]),
    ("Purple", [0x99, 0x33, 0xff]),
    ("White", [0xff, 0xff, 0xff]),
    ("Black", [0x00, 0x00, 0x00]),
];
pub const SIZES: [(&str, u8); 3] = [("Size 1", 1), ("Size 2", 2), ("Size 4", 4)];
pub const TEXT_SIZE: f32 = 16.;
const SHORTEST: f32 = 3.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Arrow,
    Rectangle,
    Circle,
    Line,
    DottedLine,
    Freehand,
    Text,
    Highlight,
    Redact,
    Steps,
    ColorPicker,
    Measure,
}

pub struct ToolInfo {
    pub tool: Tool,
    pub name: &'static str,
    pub config_id: &'static str,
    pub default_key: &'static str,
    pub icon: &'static [u8],
}

macro_rules! tool {
    ($tool:ident, $name:literal, $config_id:literal, $default_key:literal, $icon:literal) => {
        ToolInfo {
            tool: Tool::$tool,
            name: $name,
            config_id: $config_id,
            default_key: $default_key,
            icon: include_bytes!(concat!("../../assets/icons/", $icon, ".svg")),
        }
    };
}

pub const TOOLS: [ToolInfo; 12] = [
    tool!(Arrow, "Arrow", "arrow", "A", "move-up-right"),
    tool!(Rectangle, "Rectangle", "rect", "R", "square"),
    tool!(Circle, "Circle", "circle", "C", "circle"),
    tool!(Line, "Line", "line", "L", "slash"),
    tool!(DottedLine, "Dotted line", "dottedline", "D", "dotted-line"),
    tool!(Freehand, "Freehand", "freehand", "F", "pencil"),
    tool!(Text, "Text", "text", "T", "type"),
    tool!(Highlight, "Highlight", "highlight", "H", "highlighter"),
    tool!(Redact, "Redact", "blur", "B", "redact"),
    tool!(Steps, "Step numbers", "steps", "N", "list-ordered"),
    tool!(ColorPicker, "Color picker", "colorpicker", "I", "pipette"),
    tool!(Measure, "Measure", "measure", "M", "ruler"),
];

#[derive(Clone, Copy)]
pub struct Pen {
    pub tool: Tool,
    pub color: [u8; 3],
    pub width: u8,
}

impl Global for Pen {}

impl Default for Pen {
    fn default() -> Self {
        Self {
            tool: Tool::Arrow,
            color: COLORS[0].1,
            width: 2,
        }
    }
}

impl Pen {
    pub fn annotation(self, shape: Shape) -> Annotation {
        let [r, g, b] = self.color;
        Annotation {
            shape,
            color: [r, g, b, 255],
            width: self.width.into(),
        }
    }

    pub fn color_name(self) -> String {
        let named = COLORS.iter().find(|(_, color)| *color == self.color);
        named.map_or_else(|| hex(self.color), |(name, _)| (*name).into())
    }
}

pub fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

impl Tool {
    pub fn start(self, at: Point) -> Option<Shape> {
        let (from, to) = (at, at);
        Some(match self {
            Tool::Arrow => Shape::Arrow { from, to },
            Tool::Rectangle => Shape::Rectangle { from, to },
            Tool::Circle => Shape::Ellipse { from, to },
            Tool::Line => Shape::Line { from, to },
            Tool::DottedLine => Shape::DottedLine { from, to },
            Tool::Highlight => Shape::Highlight { from, to },
            Tool::Redact => Shape::Redact { from, to },
            Tool::Measure => Shape::Measure { from, to },
            Tool::Freehand => Shape::Freehand { points: vec![at] },
            Tool::Text | Tool::Steps | Tool::ColorPicker => return None,
        })
    }
}

pub fn drag_to(shape: &mut Shape, at: Point) {
    match shape {
        Shape::Arrow { to, .. }
        | Shape::Line { to, .. }
        | Shape::DottedLine { to, .. }
        | Shape::Rectangle { to, .. }
        | Shape::Ellipse { to, .. }
        | Shape::Highlight { to, .. }
        | Shape::Redact { to, .. }
        | Shape::Measure { to, .. } => *to = at,
        Shape::Freehand { points } => {
            if points.last() != Some(&at) {
                points.push(at);
            }
        }
        Shape::Text { .. } | Shape::Step { .. } => {}
    }
}

pub fn is_big_enough(shape: &Shape) -> bool {
    match shape {
        Shape::Arrow { from, to }
        | Shape::Line { from, to }
        | Shape::DottedLine { from, to }
        | Shape::Rectangle { from, to }
        | Shape::Highlight { from, to }
        | Shape::Redact { from, to }
        | Shape::Measure { from, to } => (to.x - from.x).hypot(to.y - from.y) > SHORTEST,
        Shape::Ellipse { from, to } => {
            let radius = (to.x - from.x).abs().max((to.y - from.y).abs()) / 2.;
            radius > SHORTEST
        }
        Shape::Freehand { points } => points.len() >= 2,
        Shape::Text { .. } | Shape::Step { .. } => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dragged(tool: Tool, x: f32, y: f32) -> Shape {
        let mut shape = tool.start(Point { x: 10., y: 10. }).unwrap();
        drag_to(
            &mut shape,
            Point {
                x: 10. + x,
                y: 10. + y,
            },
        );
        shape
    }

    #[test]
    fn a_short_drag_draws_nothing() {
        for tool in [
            Tool::Arrow,
            Tool::Line,
            Tool::DottedLine,
            Tool::Rectangle,
            Tool::Highlight,
            Tool::Redact,
            Tool::Measure,
        ] {
            assert!(!is_big_enough(&dragged(tool, 0., -3.)), "{tool:?}");
            assert!(is_big_enough(&dragged(tool, -2.5, 2.5)), "{tool:?}");
        }
        assert!(!is_big_enough(&dragged(Tool::Circle, 6., -6.)));
        assert!(is_big_enough(&dragged(Tool::Circle, 0., -7.)));
        assert!(!is_big_enough(&dragged(Tool::Freehand, 0., 0.)));
        assert!(is_big_enough(&dragged(Tool::Freehand, 0.5, 0.)));
    }

    #[test]
    fn the_click_tools_do_not_drag() {
        for info in TOOLS {
            let clicks = matches!(info.tool, Tool::Text | Tool::Steps | Tool::ColorPicker);
            let shape = info.tool.start(Point { x: 0., y: 0. });
            assert_eq!(shape.is_none(), clicks, "{}", info.name);
        }
    }
}
