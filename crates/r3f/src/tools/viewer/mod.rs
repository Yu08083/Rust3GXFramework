mod bytes;
mod code;
mod words;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

pub use words::explain;

use super::actions;
use super::search::Kind;
use crate::controller::Key;
use crate::gfx::{Area, Canvas, Color};
use crate::process::{Process, code_range, is_mapped};
use crate::sync::Local;
use crate::ui::{Input, Keyboard, MessageBox, draw_frame, is_closing, theme};
use crate::{code as rewrites, tools::names};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    Bytes,
    Words,
    Code,
}

impl View {
    pub fn guess(address: u32) -> Self {
        if code_range().contains(&address) { Self::Code } else { Self::Words }
    }

    fn next(self) -> Self {
        match self {
            Self::Bytes => Self::Words,
            Self::Words => Self::Code,
            Self::Code => Self::Bytes,
        }
    }

    fn stride(self) -> u32 {
        if self == Self::Bytes { 16 } else { 4 }
    }
}

const ROWS: u32 = 12;
const ROW_HEIGHT: usize = 13;
const LETTER: usize = 6;
const ADDRESS_WIDTH: usize = LETTER * 8;

pub struct Viewer {
    view: View,
    top: u32,
    cursor: u32,
    unit: u32,
    base: u32,
    visited: Vec<(u32, View)>,
}

static LAST: Local<(u32, View, u32)> = Local::new((0, View::Bytes, 1));

pub fn open_last() {
    const HEAP: u32 = 0x0800_0000;
    let (address, view, _) = LAST.with(|last| *last);
    open(if address == 0 { HEAP } else { address }, view);
}

pub fn open(address: u32, view: View) {
    let Some(mut stage) = names::open_stage() else { return };
    let mut viewer = Viewer::new(address, view);
    loop {
        LAST.with(|last| *last = (viewer.cursor, viewer.view, viewer.unit));
        let input = stage.show(|top, bottom| {
            viewer.draw_top(top);
            viewer.draw_bottom(bottom);
        });
        if stage.is_leaving(input) {
            if is_closing() || !viewer.go_back() {
                return;
            }
        } else {
            viewer.handle(input);
            if is_closing() {
                return;
            }
        }
    }
}

impl Viewer {
    pub fn new(address: u32, view: View) -> Self {
        let unit = LAST.with(|last| last.2);
        let mut viewer = Self { view, top: 0, cursor: 0, unit, base: address & !3, visited: Vec::new() };
        viewer.jump(address);
        viewer
    }

    pub fn go_back(&mut self) -> bool {
        let previous = self.visited.pop();
        if let Some((address, view)) = previous {
            self.view = view;
            self.jump(address);
        }
        previous.is_some()
    }

    pub fn show(&mut self, address: u32, view: View) {
        self.visited.clear();
        let is_visible = self.view == view && address.wrapping_sub(self.top) < (ROWS - 2) * view.stride();
        self.view = view;
        if is_visible { self.select(address) } else { self.jump(address) }
    }

    fn step(&self) -> u32 {
        if self.view == View::Bytes { self.unit } else { 4 }
    }

    fn select(&mut self, address: u32) {
        let stride = self.view.stride();
        self.cursor = address & !(self.step() - 1);
        let row = self.cursor & !(stride - 1);
        let last = (ROWS - 1) * stride;
        if row < self.top {
            self.top = row;
        } else if row - self.top > last {
            self.top = row - last;
        }
    }

    fn jump(&mut self, address: u32) {
        let stride = self.view.stride();
        self.top = (address & !(stride - 1)).saturating_sub(stride * 2);
        self.select(address);
    }

    fn visit(&mut self, address: u32, view: View) {
        const MEMORY: usize = 32;
        if self.visited.len() == MEMORY {
            self.visited.remove(0);
        }
        self.visited.push((self.cursor, self.view));
        self.view = view;
        self.base = address & !3;
        self.jump(address);
    }

    pub fn handle(&mut self, input: Input) {
        let (row, page) = (self.view.stride(), self.view.stride() * ROWS);
        let side = if self.view == View::Bytes { self.unit } else { page };
        let moves = [
            (Key::DPadUp, row.wrapping_neg()),
            (Key::DPadDown, row),
            (Key::DPadLeft, side.wrapping_neg()),
            (Key::DPadRight, side),
            (Key::L, page.wrapping_neg()),
            (Key::R, page),
        ];
        if let Some((_, distance)) = moves.into_iter().find(|(key, _)| input.is(*key)) {
            self.select(self.cursor.wrapping_add(distance));
        } else if input.is(Key::A) {
            self.edit();
        } else if input.is(Key::Start) {
            self.view = self.view.next();
            self.jump(self.cursor);
        } else if input.is(Key::X) {
            if let Some((address, view)) = actions::choose(self.cursor, self.kind()) {
                self.visit(address, view.unwrap_or(self.view));
            }
        } else if input.is(Key::Y) {
            if self.view == View::Bytes {
                self.unit = if self.unit == 4 { 1 } else { self.unit * 2 };
                self.select(self.cursor);
            } else if let Some((address, view)) = self.destination() {
                self.visit(address, view);
            }
        }
    }

    fn kind(&self) -> Kind {
        match self.step() {
            1 => Kind::U8,
            2 => Kind::U16,
            _ => Kind::U32,
        }
    }

    fn destination(&self) -> Option<(u32, View)> {
        if self.view == View::Code {
            return code::destination(rewrites::visible(self.cursor)?, self.cursor);
        }
        let address = Process::read32(self.cursor & !3)?;
        is_mapped(address, 1).then(|| (address, View::guess(address)))
    }

    fn edit(&mut self) {
        let size = self.step();
        let Some(old) = read(self.cursor, size) else {
            return MessageBox::show("ここにはメモリがありません。");
        };
        let digits = size as usize * 2;
        let keyboard = Keyboard::new(format!("{:08X}", self.cursor)).max(u32::MAX >> (32 - size * 8));
        let Some(value) = keyboard.initial(format!("{old:0digits$X}")).max_length(digits).open_hex() else {
            return;
        };
        if !write(self.cursor, size, value) {
            MessageBox::show("書き込めませんでした。他のチートが同じ命令を書き換えています。");
        }
    }

    pub fn draw_top(&self, top: &mut Canvas) {
        let area = draw_frame(top, "", &[]);
        let rows = (0..ROWS).map(|row| {
            let address = self.top.wrapping_add(row * self.view.stride());
            let area = Area { y: area.y + ROW_HEIGHT * (row as usize + 1) + 6, height: ROW_HEIGHT, ..area };
            (address, area)
        });
        match self.view {
            View::Bytes => self.draw_bytes(top, area, rows),
            View::Words => self.draw_words(top, area, rows),
            View::Code => self.draw_code(top, area, rows),
        }
    }

    fn draw_bottom(&self, bottom: &mut Canvas) {
        let follow = if self.view == View::Bytes {
            ["1バイト", "2バイト", "4バイト"][self.unit.trailing_zeros() as usize]
        } else {
            "先へ"
        };
        let buttons = [
            (Key::A, "書き換える"),
            (Key::Y, follow),
            (Key::X, "その他"),
            (Key::Start, "見方"),
            (Key::L, "前"),
            (Key::R, "次"),
            (Key::B, if self.visited.is_empty() { "閉じる" } else { "戻る" }),
        ];
        let name = names::describe(self.cursor).unwrap_or_default();
        let area = draw_frame(bottom, &format!("{:08X} {name}", self.cursor), &buttons);
        let text = if self.view == View::Code { self.explain_code() } else { self.explain_value() };
        bottom.paragraph(area, &text.unwrap_or("ここにはメモリがありません。".into()), theme().text);
    }

    fn draw_cursor(&self, canvas: &mut Canvas, address: u32, row: Area) {
        if address == self.cursor {
            let line = Area::new(row.x - 4, row.y - 1, row.width + 8, ROW_HEIGHT);
            canvas.fill(line, theme().selection);
        }
    }

    fn draw_address(canvas: &mut Canvas, address: u32, row: Area) {
        let color = if names::exact(address).is_some() { Color::Yellow } else { theme().hint };
        canvas.text(row.x, row.y, ADDRESS_WIDTH, &format!("{address:08X}"), color);
    }

    fn explain_value(&self) -> Option<String> {
        let (byte, half, word) = (read(self.cursor, 1)?, read(self.cursor, 2)?, read(self.cursor, 4)?);
        let letters: String = word.to_le_bytes().iter().map(|byte| printable(*byte)).collect();
        let wide = char::from_u32(half).filter(|character| !character.is_control()).unwrap_or('.');
        let fraction = Kind::F32.format(word.into(), false);
        Some(format!(
            "1バイト  {byte}\n2バイト  {half}\n4バイト  {word}\n小数　　 {fraction}\n文字　　 {letters}　{wide}"
        ))
    }
}

fn read(address: u32, size: u32) -> Option<u32> {
    let address = address & !(size - 1);
    match size {
        1 => Process::read8(address).map(u32::from),
        2 => Process::read16(address).map(u32::from),
        _ => Process::read32(address),
    }
}

pub fn write(address: u32, size: u32, value: u32) -> bool {
    if code_range().contains(&address) {
        let word = address & !3;
        let (shift, mask) = ((address - word) * 8, u32::MAX >> (32 - size * 8));
        let Some(old) = Process::read32(word) else { return false };
        let new = old & !(mask << shift) | (value & mask) << shift;
        return rewrites::patch(word, &[new]).is_ok();
    }
    match size {
        1 => Process::write8(address, value as u8),
        2 => Process::write16(address, value as u16),
        _ => Process::write32(address, value),
    }
}

fn printable(byte: u8) -> char {
    if byte.is_ascii_graphic() || byte == b' ' { char::from(byte) } else { '.' }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn viewer(view: View) -> Viewer {
        let top = 0x0800_0000;
        Viewer { view, top, cursor: top, unit: 1, base: top, visited: Vec::new() }
    }

    #[test]
    fn the_view_follows_the_cursor() {
        let mut viewer = viewer(View::Bytes);
        viewer.select(0x0800_00BF);
        assert_eq!(viewer.top, 0x0800_0000, "最後の行までは動かない");
        viewer.select(0x0800_00C0);
        assert_eq!(viewer.top, 0x0800_0010);
        viewer.select(0x0800_0004);
        assert_eq!(viewer.top, 0x0800_0000);
        viewer.unit = 4;
        viewer.select(0x0800_1237);
        assert_eq!((viewer.top, viewer.cursor), (0x0800_1180, 0x0800_1234));
        viewer.jump(0x0000_0008);
        assert_eq!((viewer.top, viewer.cursor), (0, 8));
    }

    #[test]
    fn visits_are_remembered() {
        let mut viewer = viewer(View::Code);
        viewer.select(0x0010_0004);
        viewer.visit(0x0020_0000, View::Words);
        assert_eq!((viewer.cursor, viewer.base, viewer.top), (0x0020_0000, 0x0020_0000, 0x001F_FFF8));
        assert_eq!(viewer.visited, [(0x0010_0004, View::Code)]);
    }
}
