use crate::controller::Key;
use crate::gfx::{Area, Canvas, LINE_HEIGHT};
use crate::ui::theme;

#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct List {
    pub selected: usize,
    top: usize,
}

const ROW_HEIGHT: usize = 16;
pub(crate) const ROWS: usize = 10;

impl List {
    pub const START: Self = Self { selected: 0, top: 0 };

    pub fn select(&mut self, index: usize) {
        self.selected = index;
        self.top = self.top.clamp((index + 1).saturating_sub(ROWS), index);
    }

    pub fn fit(&mut self, count: usize) {
        self.top = self.top.min(count.saturating_sub(ROWS));
        self.select(self.selected.min(count.saturating_sub(1)));
    }

    pub fn handle(&mut self, key: Key, count: usize) {
        let Some(last) = count.checked_sub(1) else { return };
        let from = self.selected;
        self.select(if key.contains(Key::DPadUp) {
            from.checked_sub(1).unwrap_or(last)
        } else if key.contains(Key::DPadDown) {
            if from == last { 0 } else { from + 1 }
        } else if key.contains(Key::DPadLeft) {
            from.saturating_sub(ROWS)
        } else if key.contains(Key::DPadRight) {
            (from + ROWS).min(last)
        } else {
            return;
        });
    }

    pub fn draw(
        &self,
        canvas: &mut Canvas,
        area: Area,
        count: usize,
        mut draw_row: impl FnMut(&mut Canvas, usize, Area),
    ) {
        let theme = theme();
        for (row, index) in (self.top..count).take(ROWS).enumerate() {
            let y = area.y + row * ROW_HEIGHT;
            if index == self.selected {
                canvas.fill(Area::new(area.x - 4, y, area.width + 8, ROW_HEIGHT), theme.selection);
            }
            let text_top = y + (ROW_HEIGHT - LINE_HEIGHT) / 2;
            draw_row(canvas, index, Area::new(area.x, text_top, area.width, LINE_HEIGHT));
        }
        let track = Area { height: ROWS * ROW_HEIGHT, ..area };
        draw_scroll_bar(canvas, track, self.top, ROWS, count);
    }
}

pub(super) fn draw_scroll_bar(canvas: &mut Canvas, area: Area, top: usize, shown: usize, count: usize) {
    if count > shown {
        let (y, height) = (area.height * top / count, area.height * shown / count);
        canvas.fill(Area::new(area.right() + 5, area.y + y, 2, height.max(4)), theme().hint);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_wraps_and_scrolls() {
        let mut list = List::default();
        let mut press = |key| {
            list.handle(key, 14);
            (list.selected, list.top)
        };
        assert_eq!(press(Key::DPadUp), (13, 4));
        assert_eq!(press(Key::DPadDown), (0, 0));
        assert_eq!(press(Key::DPadRight), (10, 1));
        assert_eq!(press(Key::DPadRight), (13, 4));
        assert_eq!(press(Key::DPadUp), (12, 4), "見えている範囲なら動かさない");
        assert_eq!(press(Key::DPadLeft), (2, 2));
        assert_eq!(press(Key::DPadLeft), (0, 0));
        assert_eq!(press(Key::X), (0, 0));
    }

    #[test]
    fn a_shorter_list_keeps_a_valid_selection() {
        let mut list = List::default();
        list.select(25);
        assert_eq!((list.selected, list.top), (25, 16));
        list.fit(20);
        assert_eq!((list.selected, list.top), (19, 10));
        list.fit(3);
        assert_eq!((list.selected, list.top), (2, 0));
        list.fit(0);
        assert_eq!((list.selected, list.top), (0, 0));
    }

    #[test]
    fn an_empty_list_stays_at_zero() {
        let mut list = List::default();
        for key in [Key::DPadUp, Key::DPadDown, Key::DPadLeft, Key::DPadRight] {
            list.handle(key, 0);
            assert_eq!((list.selected, list.top), (0, 0));
        }
    }
}
