use alloc::vec::Vec;

use crate::controller::Key;
use crate::gfx::{Area, Canvas, rows_in, wrap};
use crate::ui::list::draw_scroll_bar;
use crate::ui::{Stage, draw_frame, theme};

pub struct MessageBox;

impl MessageBox {
    pub fn show(text: impl AsRef<str>) {
        ask("メッセージ", text.as_ref(), &[(Key::A, "閉じる")]);
    }

    pub fn yes_no(text: impl AsRef<str>) -> bool {
        ask("メッセージ", text.as_ref(), &[(Key::A, "はい"), (Key::B, "いいえ")])
    }
}

pub(crate) fn ask(title: &str, text: &str, buttons: &[(Key, &str)]) -> bool {
    let Some(mut stage) = Stage::open() else { return false };
    let mut view = TextView::new(text);
    loop {
        let input = stage.show(|top, bottom| {
            let area = draw_frame(top, title, &[]);
            view.draw(top, area);
            draw_frame(bottom, "", buttons);
        });
        if input.is(Key::A) {
            return true;
        }
        if input.is(Key::B) {
            return false;
        }
        view.handle(input.key);
    }
}

pub(crate) struct TextView<'a> {
    text: &'a str,
    lines: Vec<&'a str>,
    width: usize,
    top: usize,
    rows: usize,
}

impl<'a> TextView<'a> {
    pub fn new(text: &'a str) -> Self {
        Self { text, lines: Vec::new(), width: 0, top: 0, rows: 1 }
    }

    pub fn handle(&mut self, key: Key) {
        let page = self.rows.saturating_sub(1).max(1);
        let last = self.lines.len().saturating_sub(self.rows);
        let top = if key.contains(Key::DPadUp) {
            self.top.saturating_sub(1)
        } else if key.contains(Key::DPadDown) {
            self.top + 1
        } else if key.contains(Key::DPadLeft) {
            self.top.saturating_sub(page)
        } else if key.contains(Key::DPadRight) {
            self.top + page
        } else {
            self.top
        };
        self.top = top.min(last);
    }

    pub fn draw(&mut self, canvas: &mut Canvas, area: Area) {
        if self.width != area.width {
            self.width = area.width;
            self.lines = wrap(self.text, area.width).collect();
        }
        self.rows = rows_in(area);
        canvas.lines(area, self.lines.iter().skip(self.top).copied(), theme().text);
        draw_scroll_bar(canvas, area, self.top, self.rows, self.lines.len());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::Color;
    use crate::sync::test_alone;

    #[test]
    fn long_text_scrolls_and_stops_at_the_ends() {
        let _alone = test_alone();
        let mut canvas = Canvas::new(100, 100, Color::Black).unwrap();
        let mut view = TextView::new("1\n2\n3\n4\n5\n6\n7\n8\n9\n10");
        view.draw(&mut canvas, Area::new(0, 0, 90, 60));
        let mut press = |key| {
            view.handle(key);
            view.top
        };
        assert_eq!([press(Key::DPadUp), press(Key::DPadDown), press(Key::DPadRight)], [0, 1, 4]);
        assert_eq!([press(Key::DPadRight), press(Key::DPadDown), press(Key::DPadLeft)], [6, 6, 3]);

        let mut short = TextView::new("短い");
        short.draw(&mut canvas, Area::new(0, 0, 90, 60));
        short.handle(Key::DPadDown);
        assert_eq!(short.top, 0);
    }
}
