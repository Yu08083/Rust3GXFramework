use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use super::{ADDRESS_WIDTH, LETTER, ROW_HEIGHT, ROWS, View, Viewer};
use crate::arm::{Target, disassemble, leaves_function};
use crate::gfx::{Area, Canvas, Color};
use crate::process::{MappedRange, Process, is_mapped, read_mapped};
use crate::tools::names;
use crate::tools::trace::{self, Mark};
use crate::tools::viewer::words;
use crate::ui::theme;
use crate::{code as rewrites, tools::references};

const STOPPED_COLOR: Color = Color::rgb(0x20, 0x50, 0x70);

pub(super) fn destination(word: u32, address: u32) -> Option<(u32, View)> {
    let target = match Target::of(word, address)? {
        Target::Call(target) | Target::Jump(target) => return Some((target & !1, View::Code)),
        Target::Address(target) => target,
        Target::Data(place) => match Process::read32(place) {
            Some(value) if is_mapped(value, 1) => value,
            _ => return Some((place, View::Words)),
        },
    };
    is_mapped(target, 1).then(|| (target, View::guess(target)))
}

fn constants_in(range: Range<u32>) -> Vec<u32> {
    const REACH: u32 = 4096;
    let from = range.start.saturating_sub(REACH);
    let mut mapped = MappedRange::default();
    let around = (from..range.end.saturating_add(REACH)).step_by(4);
    let words = around
        .filter(|address| mapped.contains(*address, 4))
        .map(|address| (address, unsafe { read_mapped(address) }));
    let places = words.chain(rewrites::hidden()).filter_map(|(address, word)| {
        let is_double = word & 0x0F00_0F00 == 0x0D00_0B00;
        match Target::of(word, address)? {
            Target::Data(place) => Some([place, if is_double { place + 4 } else { place }]),
            _ => None,
        }
    });
    places.flatten().filter(|place| range.contains(place)).collect()
}

fn describe(word: u32, address: u32) -> String {
    let text = disassemble(word, address);
    let name = Target::of(word, address).and_then(|target| {
        let target = target.address();
        Some((format!("0x{target:08X}"), names::exact(target & !1)?))
    });
    match name {
        Some((target, name)) => text.replace(&target, &name),
        None => text,
    }
}

fn constant(word: u32, address: u32) -> Option<u32> {
    match Target::of(word, address)? {
        Target::Data(place) => Process::read32(place),
        _ => None,
    }
}

impl Viewer {
    pub(super) fn draw_code(&self, canvas: &mut Canvas, area: Area, rows: impl Iterator<Item = (u32, Area)>) {
        const WORD: usize = ADDRESS_WIDTH + LETTER;
        const TEXT: usize = WORD + LETTER * 9;
        let theme = theme();
        let function = names::describe(self.top).unwrap_or_default();
        canvas.text(area.x, area.y, area.width, &format!("命令　{function}"), theme.hint);
        let constants = constants_in(self.top..self.top.saturating_add(ROWS * 4));
        let stopped_at = trace::stopped_at();
        for (address, row) in rows {
            self.draw_cursor(canvas, address, row);
            if stopped_at == Some(address) {
                canvas.fill(Area::new(row.x - 4, row.y - 1, row.width + 8, ROW_HEIGHT), STOPPED_COLOR);
            }
            if let Some(mark) = trace::mark(address) {
                let color = if mark == Mark::Stops { Color::Red } else { Color::Green };
                canvas.fill(Area::new(row.x - 5, row.y - 1, 3, ROW_HEIGHT), color);
            }
            Self::draw_address(canvas, address, row);
            let Some(word) = rewrites::visible(address) else {
                canvas.text(row.x + WORD, row.y, LETTER * 8, "--------", theme.hint);
                continue;
            };
            let color = if rewrites::is_patched(address) { Color::Red } else { theme.hint };
            canvas.text(row.x + WORD, row.y, LETTER * 8, &format!("{word:08X}"), color);
            if constants.contains(&address) {
                let (meaning, color) = words::explain(word);
                canvas.text(row.x + TEXT, row.y, row.width - TEXT, &format!("定数　{meaning}"), color);
                continue;
            }

            let mut text = describe(word, address);
            let color = match Target::of(word, address) {
                Some(Target::Call(_)) => Color::Cyan,
                Some(Target::Jump(_)) => Color::Yellow,
                _ if leaves_function(word) => Color::Orange,
                _ if text.starts_with(".word") => theme.hint,
                _ => theme.text,
            };
            if let Some(value) = constant(word, address) {
                let place = text.find("[pc").unwrap_or(text.len());
                text.replace_range(
                    place..,
                    &format!("={}", names::exact(value).unwrap_or(format!("{value:08X}"))),
                );
            }
            canvas.text(row.x + TEXT, row.y, row.width - TEXT, &text, color);
        }
    }

    pub(super) fn explain_code(&self) -> Option<String> {
        let address = self.cursor;
        let word = rewrites::visible(address)?;
        let mut text = describe(word, address);
        if let Some(value) = constant(word, address) {
            let (meaning, _) = words::explain(value);
            text += &format!("\n定数　{value:08X}　{meaning}");
        } else if let Some(target) = Target::of(word, address) {
            let name = names::describe(target.address() & !1).unwrap_or_default();
            text += &format!("\n行き先　{:08X}　{name}", target.address());
        }
        if let Some(start) = references::function_start(address) {
            text += &format!("\n関数の先頭から　+{:X}", address - start);
        }
        if rewrites::is_patched(address)
            && let Some(original) = rewrites::original(address)
        {
            text += &format!("\n元の命令　{}", disassemble(original, address));
        }
        Some(text)
    }
}
