mod keyboard;
mod list;
mod message_box;
mod theme;

use alloc::format;
use alloc::vec::Vec;

pub use keyboard::Keyboard;
pub(crate) use list::List;
pub use message_box::MessageBox;
pub(crate) use message_box::{TextView, ask};
pub use theme::Theme;
pub(crate) use theme::{set_theme, theme};

use crate::controller::{Controller, Key, Touch};
use crate::gfx::{self, Area, BOTTOM_AREA, Canvas, Color, LINE_HEIGHT, text_width};
use crate::pause::{Paused, pause, settle};
use crate::settings::settings;
use crate::sync::Local;
use crate::sys::loader::show_error;
use crate::{frame, osd};

pub(crate) struct Stage {
    is_outermost: bool,
    pub repeating: Key,
    repeat_in: u32,
    _paused: Paused,
}

#[derive(Clone, Copy)]
pub(crate) struct Input {
    pub key: Key,
    pub touch: Option<(usize, usize)>,
}

impl Input {
    pub fn is(&self, key: Key) -> bool {
        self.key.contains(key)
    }
}

impl Stage {
    const REPEAT_DELAY: u32 = 18;
    const REPEAT_INTERVAL: u32 = 4;

    pub fn open() -> Option<Self> {
        Controller::use_touch_and_circle_pad();
        let paused = pause();
        let is_outermost = !gfx::is_borrowed();
        if is_outermost {
            IS_CLOSING.with(|is_closing| *is_closing = false);
            settle();
            osd::hide();
            if !gfx::borrow(theme().background) {
                show_error(
                    c"R3F",
                    format_args!("The screen is off or there is not enough memory.\n{}", gfx::Registers),
                );
                return None;
            }
        }
        Some(Self { is_outermost, repeating: Key::DPAD, repeat_in: Self::REPEAT_DELAY, _paused: paused })
    }

    pub fn draw(&mut self, draw: impl FnOnce(&mut Canvas, &mut Canvas)) {
        BUTTONS.with(Vec::clear);
        gfx::draw(draw);
    }

    pub fn show(&mut self, draw: impl FnOnce(&mut Canvas, &mut Canvas)) -> Input {
        self.draw(draw);
        loop {
            if let Some(input) = self.poll() {
                return input;
            }
        }
    }

    pub fn is_leaving(&self, input: Input) -> bool {
        let closes_all = Controller::is_only_key_pressed(settings(|settings| settings.open_key));
        if closes_all {
            IS_CLOSING.with(|is_closing| *is_closing = true);
        }
        closes_all || input.is(Key::B)
    }

    pub fn poll(&mut self) -> Option<Input> {
        frame::wait();
        gfx::follow_swap();

        let touch =
            Touch::position().filter(|_| Controller::is_key_pressed(Key::Touchpad)).and_then(in_window);
        let key = Controller::keys_pressed().as_buttons();
        if key != Key::NONE || touch.is_some() {
            self.repeat_in = Self::REPEAT_DELAY;
            let button = touch.and_then(button_at);
            return Some(match button {
                Some(button) => Input { key: button, touch: None },
                None => Input { key, touch },
            });
        }

        let held = Controller::keys_down().as_buttons().only(self.repeating);
        self.repeat_in -= 1;
        if held == Key::NONE {
            self.repeat_in = Self::REPEAT_DELAY;
        } else if self.repeat_in == 0 {
            self.repeat_in = Self::REPEAT_INTERVAL;
            return Some(Input { key: held, touch: None });
        }
        None
    }
}

static IS_CLOSING: Local<bool> = Local::new(false);

pub(crate) fn is_closing() -> bool {
    IS_CLOSING.with(|is_closing| *is_closing)
}

pub(crate) fn keep_open() {
    IS_CLOSING.with(|is_closing| *is_closing = false);
}

fn in_window((x, y): (u32, u32)) -> Option<(usize, usize)> {
    let x = (x as usize).checked_sub(BOTTOM_AREA.x)?;
    let y = (y as usize).checked_sub(BOTTOM_AREA.y)?;
    (x < BOTTOM_AREA.width && y < BOTTOM_AREA.height).then_some((x, y))
}

impl Drop for Stage {
    fn drop(&mut self) {
        const RELEASE_FRAMES: u32 = 60;

        if self.is_outermost {
            gfx::release();
            for _ in 0..RELEASE_FRAMES {
                frame::wait();
                if Controller::keys_down().only(Key::BUTTONS | Key::Touchpad) == Key::NONE {
                    break;
                }
            }
        }
    }
}

const MARGIN_X: usize = 12;
const MARGIN_Y: usize = 9;

pub(crate) fn draw_frame(canvas: &mut Canvas, title: &str, buttons: &[(Key, &str)]) -> Area {
    let theme = theme();
    let (width, height) = (canvas.width, canvas.height);
    let mut area = Area::new(MARGIN_X, MARGIN_Y, width - MARGIN_X * 2, height - MARGIN_Y * 2);

    canvas.clear();
    canvas.outline(Area::new(3, 3, width - 6, height - 6), theme.frame);
    if !title.is_empty() {
        const TITLE_HEIGHT: usize = LINE_HEIGHT + 9;
        canvas.text(area.x, area.y, area.width, title, theme.text);
        canvas.fill(Area::new(area.x - 4, area.y + LINE_HEIGHT + 4, area.width + 8, 1), theme.frame);
        area.y += TITLE_HEIGHT;
        area.height -= TITLE_HEIGHT;
    }
    if !buttons.is_empty() {
        area.height -= draw_buttons(canvas, area, buttons);
    }
    area
}

pub(crate) fn draw_check_box(canvas: &mut Canvas, row: Area, is_on: bool) {
    canvas.outline(Area::new(row.x, row.y, 12, 12), theme().text);
    if is_on {
        for (x, y) in [(2, 5), (3, 6), (4, 7), (5, 6), (6, 5), (7, 4), (8, 3), (9, 2)] {
            canvas.fill(Area::new(row.x + x, row.y + y, 1, 3), Color::Green);
        }
    }
}

static BUTTONS: Local<Vec<(Area, Key)>> = Local::new(Vec::new());

fn button_at((x, y): (usize, usize)) -> Option<Key> {
    BUTTONS.with(|buttons| buttons.iter().find(|(area, _)| area.contains(x, y)).map(|(_, key)| *key))
}

fn draw_buttons(canvas: &mut Canvas, area: Area, buttons: &[(Key, &str)]) -> usize {
    const HEIGHT: usize = 18;
    const PADDING: usize = 4;
    const GAP: usize = 4;

    let theme = theme();
    let labels = buttons.iter().map(|(key, label)| (*key, format!("{key}"), *label));
    let mut placed: Vec<(Area, Key, _, _)> = Vec::new();
    let (mut x, mut y) = (0, 0);
    for (key, name, label) in labels {
        let width = text_width(&name) + PADDING * 3 + text_width(label);
        if x > 0 && x + width > area.width {
            (x, y) = (0, y + HEIGHT + GAP);
        }
        placed.push((Area::new(area.x + x, y, width, HEIGHT), key, name, label));
        x += width + GAP;
    }
    let height = y + HEIGHT;
    for (mut button, key, name, label) in placed {
        button.y += area.bottom() - height;
        canvas.outline(button, theme.hint);
        let (x, y) = (button.x + PADDING, button.y + (HEIGHT - LINE_HEIGHT) / 2);
        canvas.text(x, y, button.width, &name, theme.hint);
        canvas.text(x + text_width(&name) + PADDING, y, button.width, label, theme.text);
        BUTTONS.with(|buttons| buttons.push((button, key)));
    }
    height + GAP
}
