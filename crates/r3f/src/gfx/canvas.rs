use alloc::vec::Vec;

use super::color::Color;
use super::font::{Glyph, LINE_HEIGHT, text_width};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Area {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
}

impl Area {
    pub const fn new(x: usize, y: usize, width: usize, height: usize) -> Self {
        Self { x, y, width, height }
    }

    pub const fn right(self) -> usize {
        self.x + self.width
    }

    pub const fn bottom(self) -> usize {
        self.y + self.height
    }

    pub const fn overlaps(self, other: Self) -> bool {
        self.x < other.right() && other.x < self.right() && self.y < other.bottom() && other.y < self.bottom()
    }

    pub fn union(self, other: Self) -> Self {
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        let (right, bottom) = (self.right().max(other.right()), self.bottom().max(other.bottom()));
        Self::new(x, y, right - x, bottom - y)
    }

    pub const fn contains(self, x: usize, y: usize) -> bool {
        self.x <= x && x < self.right() && self.y <= y && y < self.bottom()
    }
}

pub(crate) struct Canvas {
    pub width: usize,
    pub height: usize,
    blocks: Vec<u32>,
    colors: Vec<Color>,
    pub has_shadow: bool,
}

impl Canvas {
    const MAX_COLORS: usize = 256;

    pub fn new(width: usize, height: usize, background: Color) -> Option<Self> {
        let mut blocks = Vec::new();
        blocks.try_reserve_exact(width * height / 4).ok()?;
        blocks.resize(width * height / 4, 0);
        Some(Self { width, height, blocks, colors: alloc::vec![background], has_shadow: false })
    }

    pub(super) fn blocks(&self) -> &[u32] {
        &self.blocks
    }

    pub(super) fn colors(&self) -> &[Color] {
        &self.colors
    }

    fn index_of(&mut self, color: Color) -> u8 {
        let known = self.colors.iter().skip(1).position(|other| *other == color).map(|index| index + 1);
        let index = known.unwrap_or_else(|| {
            if self.colors.len() < Self::MAX_COLORS {
                self.colors.push(color);
            }
            self.colors.len() - 1
        });
        index as u8
    }

    pub fn clear(&mut self) {
        self.blocks.fill(0);
    }

    fn column(&mut self, x: usize, y: usize, height: usize) -> &mut [u8] {
        let bytes = self.blocks.len() * 4;
        let pixels = unsafe { core::slice::from_raw_parts_mut(self.blocks.as_mut_ptr().cast::<u8>(), bytes) };
        let start = x * self.height + (self.height - y - height);
        &mut pixels[start..start + height]
    }

    pub fn fill(&mut self, area: Area, color: Color) {
        let index = self.index_of(color);
        let y = area.y.min(self.height);
        let height = area.bottom().min(self.height) - y;
        for x in area.x..area.right().min(self.width) {
            self.column(x, y, height).fill(index);
        }
    }

    pub fn outline(&mut self, area: Area, color: Color) {
        let Area { x, y, width, height } = area;
        self.fill(Area::new(x, y, width, 1), color);
        self.fill(Area::new(x, y + height - 1, width, 1), color);
        self.fill(Area::new(x, y, 1, height), color);
        self.fill(Area::new(x + width - 1, y, 1, height), color);
    }

    pub fn text(&mut self, x: usize, y: usize, width: usize, text: &str, color: Color) {
        let ellipsis = Glyph::of('…');
        let is_cut = text_width(text) > width;
        let limit = x + if is_cut { width.saturating_sub(ellipsis.width) } else { width };

        let mut at = x;
        for glyph in text.chars().map(Glyph::of) {
            if at + glyph.width > limit {
                break;
            }
            self.glyph(at, y, glyph, color);
            at += glyph.width;
        }
        if is_cut && at + ellipsis.width <= x + width {
            self.glyph(at, y, ellipsis, color);
        }
    }

    pub fn paragraph(&mut self, area: Area, text: &str, color: Color) {
        self.lines(area, wrap(text, area.width), color);
    }

    pub fn lines<'a>(&mut self, area: Area, lines: impl Iterator<Item = &'a str>, color: Color) {
        for (row, line) in lines.take(rows_in(area)).enumerate() {
            self.text(area.x, area.y + row * LINE_SPACING, area.width + HANGING, line, color);
        }
    }

    fn glyph(&mut self, x: usize, y: usize, glyph: Glyph, color: Color) {
        if self.has_shadow {
            self.stamp(x + 1, y + 1, glyph, Color::Black);
        }
        self.stamp(x, y, glyph, color);
    }

    fn stamp(&mut self, x: usize, y: usize, glyph: Glyph, color: Color) {
        if x + glyph.width > self.width || y + LINE_HEIGHT > self.height {
            return;
        }
        let index = self.index_of(color);
        for (column, bits) in glyph.columns().enumerate() {
            let pixels = self.column(x + column, y, LINE_HEIGHT);
            for (row, pixel) in pixels.iter_mut().enumerate() {
                if bits >> row & 1 != 0 {
                    *pixel = index;
                }
            }
        }
    }
}

const LINE_SPACING: usize = LINE_HEIGHT + 4;

pub(crate) const fn rows_in(area: Area) -> usize {
    (area.height + LINE_SPACING - LINE_HEIGHT) / LINE_SPACING
}

pub(crate) fn wrap(text: &str, width: usize) -> impl Iterator<Item = &str> {
    text.lines().flat_map(move |line| {
        let mut rest = Some(line);
        core::iter::from_fn(move || {
            let (line, next) = split_line(rest?, width);
            rest = next;
            Some(line)
        })
    })
}

const HANGING: usize = 12;

fn split_line(text: &str, width: usize) -> (&str, Option<&str>) {
    let mut used = 0;
    for (at, character) in text.char_indices() {
        used += Glyph::of(character).width;
        let limit = if "、。）」".contains(character) { width + HANGING } else { width };
        if used > limit && at > 0 {
            return (&text[..at], Some(&text[at..]));
        }
    }
    (text, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(canvas: &mut Canvas, x: usize, y: usize) -> u8 {
        canvas.column(x, y, 1)[0]
    }

    fn ink(canvas: &mut Canvas, area: Area) -> usize {
        let columns = area.x..area.right();
        columns.map(|x| canvas.column(x, area.y, area.height).iter().filter(|p| **p != 0).count()).sum()
    }

    fn canvas(width: usize, height: usize) -> Canvas {
        Canvas::new(width, height, Color::Black).unwrap()
    }

    #[test]
    fn colors_are_numbered_in_the_order_of_use() {
        let mut canvas = canvas(4, 4);
        let colors = [Color::Red, Color::Black, Color::Red, Color::rgb(1, 2, 3)];
        assert_eq!(colors.map(|color| canvas.index_of(color)), [1, 2, 1, 3], "背景の色とは別に数える");
        assert_eq!(canvas.colors(), [Color::Black, Color::Red, Color::Black, Color::rgb(1, 2, 3)]);
        let many = (0..300).map(|value| canvas.index_of(Color::rgb(9, (value >> 8) as u8, value as u8)));
        assert_eq!(many.max(), Some(255), "増えすぎたら、最後の色で代用する");
    }

    #[test]
    fn shadows_make_text_heavier() {
        let count = |has_shadow| {
            let mut canvas = canvas(40, 20);
            canvas.has_shadow = has_shadow;
            canvas.text(4, 4, 30, "R", Color::White);
            ink(&mut canvas, Area::new(0, 0, 40, 20))
        };
        assert!(count(true) > count(false));
    }

    #[test]
    fn fill_uses_top_left_coordinates_and_clips() {
        let mut canvas = canvas(320, 240);
        canvas.fill(Area::new(310, 2, 100, 3), Color::White);
        assert_eq!((pixel(&mut canvas, 310, 2), pixel(&mut canvas, 319, 4)), (1, 1));
        assert_eq!(ink(&mut canvas, Area::new(0, 0, 320, 240)), 10 * 3);
        canvas.fill(Area::new(400, 300, 3, 3), Color::White);
        canvas.fill(Area::new(0, 239, 2, 100), Color::White);
        assert_eq!(ink(&mut canvas, Area::new(0, 0, 320, 240)), 10 * 3 + 2);
    }

    #[test]
    fn an_outline_is_one_pixel_thick() {
        let mut canvas = canvas(40, 40);
        canvas.outline(Area::new(5, 6, 20, 10), Color::White);
        assert_eq!(ink(&mut canvas, Area::new(0, 0, 40, 40)), 20 * 2 + 8 * 2);
        assert_eq!(pixel(&mut canvas, 24, 15), 1, "右下の角");
        assert_eq!(pixel(&mut canvas, 25, 16), 0);
    }

    #[test]
    fn long_text_stays_inside_the_limit() {
        let mut canvas = canvas(100, 12);
        canvas.text(10, 0, 30, "HHHHH", Color::White);
        let fits = ink(&mut canvas, Area::new(10, 0, 30, 12));
        canvas.clear();

        canvas.text(10, 0, 29, "HHHHH", Color::White);
        assert!(ink(&mut canvas, Area::new(10, 0, 29, 12)) < fits, "末尾が省略されていない");
        assert_eq!(ink(&mut canvas, Area::new(39, 0, 61, 12)), 0, "はみ出している");
        canvas.clear();

        canvas.text(95, 0, 100, "H", Color::White);
        canvas.text(0, 5, 100, "H", Color::White);
        assert_eq!(ink(&mut canvas, Area::new(0, 0, 100, 12)), 0, "窓の外にかかる文字は描かない");
    }

    #[test]
    fn lines_break_at_the_width() {
        assert_eq!(split_line("ABCDE", 30), ("ABCDE", None));
        assert_eq!(split_line("ABCDE", 29), ("ABCD", Some("E")));
        assert_eq!(split_line("AB", 1), ("A", Some("B")), "狭すぎても進む");
        assert_eq!(split_line("", 10), ("", None));
    }

    #[test]
    fn text_is_wrapped_into_lines() {
        let lines: Vec<&str> = wrap("ABCDE\n\nFG", 18).collect();
        assert_eq!(lines, ["ABC", "DE", "", "FG"], "空の行も残す");
        assert_eq!(rows_in(Area::new(0, 0, 10, 44)), 3);
        assert_eq!(rows_in(Area::new(0, 0, 10, 43)), 2);
    }

    #[test]
    fn punctuation_does_not_start_a_line() {
        assert_eq!(split_line("壁を抜ける。次", 60), ("壁を抜ける。", Some("次")));
        assert_eq!(split_line("壁を抜ける」。", 60), ("壁を抜ける」", Some("。")), "2文字ははみ出さない");
    }
}
