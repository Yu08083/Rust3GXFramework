use alloc::format;
use alloc::string::String;

use super::{ADDRESS_WIDTH, LETTER, Viewer, printable};
use crate::gfx::{Area, Canvas, Color};
use crate::process::{Process, code_range, is_mapped};
use crate::tools::names;
use crate::tools::search::Kind;
use crate::ui::theme;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Meaning {
    Zero,
    Function,
    Pointer,
    Fraction(f32),
    Text,
    Number,
}

impl Meaning {
    fn guess(word: u32, is_code: impl Fn(u32) -> bool, is_mapped: impl Fn(u32) -> bool) -> Self {
        const LOWEST: u32 = 0x0010_0000;
        let fraction = f32::from_bits(word);
        let is_text =
            word.to_le_bytes().iter().all(|byte| byte.is_ascii_alphanumeric() || b" _-./".contains(byte));
        if word == 0 {
            Self::Zero
        } else if word >= LOWEST && word.is_multiple_of(4) && is_code(word) {
            Self::Function
        } else if word >= LOWEST && is_mapped(word) {
            Self::Pointer
        } else if is_text {
            Self::Text
        } else if (1e-4..1e7).contains(&fraction.abs()) {
            Self::Fraction(fraction)
        } else {
            Self::Number
        }
    }

    pub fn of(word: u32) -> Self {
        let code = code_range();
        Self::guess(word, |address| code.contains(&address), |address| is_mapped(address, 1))
    }
}

pub fn explain(word: u32) -> (String, Color) {
    let theme = theme();
    match Meaning::of(word) {
        Meaning::Zero => ("0".into(), theme.hint),
        Meaning::Function => (format!("命令へ　{}", names::describe(word).unwrap_or_default()), Color::Cyan),
        Meaning::Pointer => {
            let content = Process::read32(word & !3).map(|word| format!("{word:08X}")).unwrap_or_default();
            (format!("→ {}", names::describe(word).unwrap_or(content)), Color::Green)
        }
        Meaning::Fraction(value) => (Kind::F32.format(value.to_bits().into(), false), Color::Orange),
        Meaning::Text => {
            let letters: String = word.to_le_bytes().iter().map(|byte| printable(*byte)).collect();
            (format!("\"{letters}\""), Color::Yellow)
        }
        Meaning::Number if word >= 0xFFFF_0000 => (format!("{}", word as i32), theme.text),
        Meaning::Number => (format!("{word}"), theme.text),
    }
}

impl Viewer {
    pub(super) fn draw_words(
        &self,
        canvas: &mut Canvas,
        area: Area,
        rows: impl Iterator<Item = (u32, Area)>,
    ) {
        const OFFSET: usize = ADDRESS_WIDTH + LETTER;
        const VALUE: usize = OFFSET + LETTER * 6;
        const MEANING: usize = VALUE + LETTER * 10;
        let theme = theme();
        canvas.text(area.x, area.y, area.width, &format!("起点 {:08X}", self.base), theme.hint);
        for (address, row) in rows {
            self.draw_cursor(canvas, address, row);
            Self::draw_address(canvas, address, row);
            let distance = address.wrapping_sub(self.base) as i32;
            if distance.unsigned_abs() < 0x1_0000 {
                let sign = if distance < 0 { '-' } else { '+' };
                let text = format!("{sign}{:X}", distance.unsigned_abs());
                canvas.text(row.x + OFFSET, row.y, LETTER * 5, &text, theme.hint);
            }
            let Some(word) = Process::read32(address) else {
                canvas.text(row.x + VALUE, row.y, LETTER * 8, "--------", theme.hint);
                continue;
            };
            let (meaning, color) = explain(word);
            canvas.text(row.x + VALUE, row.y, LETTER * 8, &format!("{word:08X}"), theme.text);
            canvas.text(row.x + MEANING, row.y, row.width - MEANING, &meaning, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_recognized() {
        let guess = |word| {
            let is_code = |address| (0x0010_0000..0x0020_0000).contains(&address);
            let is_mapped = |address| is_code(address) || (0x0800_0000..0x0900_0000).contains(&address);
            Meaning::guess(word, is_code, is_mapped)
        };
        assert_eq!(guess(0), Meaning::Zero);
        assert_eq!(guess(0x0012_3450), Meaning::Function);
        assert_eq!(guess(0x0830_1235), Meaning::Pointer);
        assert_eq!(guess(1.5_f32.to_bits()), Meaning::Fraction(1.5));
        assert_eq!(guess((-200.25_f32).to_bits()), Meaning::Fraction(-200.25));
        assert_eq!(guess(u32::from_le_bytes(*b"GARC")), Meaning::Text);
        assert_eq!(guess(999), Meaning::Number);
        assert_eq!(guess(0xFFFF_FFFF), Meaning::Number);
    }
}
