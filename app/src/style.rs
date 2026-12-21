use gpui::{Hsla, Pixels, rgb};
use rustnote_core::theme::{Rgb, Theme};

pub const FONT_FAMILY: &str = "Menlo";
pub const SYSTEM_FONT: &str = ".SystemUIFont";

const LINE_HEIGHT_RATIO: f32 = 1.5;

#[derive(Clone, Copy, PartialEq)]
pub struct Palette {
    pub background: Hsla,
    pub text: Hsla,
    pub h1: Hsla,
    pub h2: Hsla,
    pub h3: Hsla,
    pub muted: Hsla,
    pub cursor: Hsla,
    pub selection: Hsla,
    pub result: Hsla,
}

impl From<&Theme> for Palette {
    fn from(theme: &Theme) -> Self {
        Self {
            background: color(theme.background),
            text: color(theme.text),
            h1: color(theme.h1),
            h2: color(theme.h2),
            h3: color(theme.h3),
            muted: color(theme.muted),
            cursor: color(theme.cursor),
            selection: color(theme.selection),
            result: color(theme.result),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct EditorStyle {
    pub palette: Palette,
    pub font_size: Pixels,
}

impl EditorStyle {
    pub fn line_height(&self) -> Pixels {
        self.font_size * LINE_HEIGHT_RATIO
    }
}

fn color(Rgb(red, green, blue): Rgb) -> Hsla {
    rgb(u32::from(red) << 16 | u32::from(green) << 8 | u32::from(blue)).into()
}
