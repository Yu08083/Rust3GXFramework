use crate::gfx::Color;
use crate::sync::Local;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Theme {
    pub background: Color,
    pub text: Color,
    pub frame: Color,
    pub selection: Color,
    pub hint: Color,
}

impl Theme {
    pub const DEFAULT: Self = Self {
        background: Color::Black,
        text: Color::White,
        frame: Color::White,
        selection: Color::DarkGray,
        hint: Color::Gray,
    };
}

static THEME: Local<Theme> = Local::new(Theme::DEFAULT);

pub(crate) fn theme() -> Theme {
    THEME.with(|theme| *theme)
}

pub(crate) fn set_theme(theme: Theme) {
    THEME.with(|current| *current = theme);
}
