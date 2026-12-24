use alloc::format;
use alloc::string::String;

use super::{LETTER, Viewer};
use crate::gfx::{Area, Canvas, Color, LINE_HEIGHT};
use crate::process::{MappedRange, read_mapped};
use crate::ui::theme;

const COLUMNS: u32 = 16;

impl Viewer {
    pub(super) fn draw_bytes(
        &self,
        canvas: &mut Canvas,
        area: Area,
        rows: impl Iterator<Item = (u32, Area)>,
    ) {
        let theme = theme();
        let mut mapped = MappedRange::default();
        let mut text = String::new();
        for column in 0..COLUMNS {
            let x = area.x + column_offset(column);
            canvas.text(x, area.y, LETTER * 2, &format!("{column:2X}"), theme.hint);
        }
        for (address, row) in rows {
            Self::draw_address(canvas, address, row);
            for column in 0..COLUMNS {
                let address = address.wrapping_add(column);
                let x = row.x + column_offset(column);
                let is_selected = (self.cursor..self.cursor + self.unit).contains(&address);
                if is_selected {
                    let cell = Area::new(x - 1, row.y - 1, LETTER * 2 + 2, LINE_HEIGHT + 1);
                    canvas.fill(cell, theme.selection);
                }
                text.clear();
                if mapped.contains(address, 1) {
                    let byte: u8 = unsafe { read_mapped(address) };
                    let color = match (is_selected, byte) {
                        (true, _) => Color::Yellow,
                        (false, 0) => theme.hint,
                        _ => theme.text,
                    };
                    push_hex(&mut text, byte);
                    canvas.text(x, row.y, LETTER * 2, &text, color);
                } else {
                    canvas.text(x, row.y, LETTER * 2, "--", theme.hint);
                }
            }
        }
    }
}

fn column_offset(column: u32) -> usize {
    let column = column as usize;
    LETTER * 9 + column * (LETTER * 2 + 3) + column / 4 * 4
}

fn push_hex(text: &mut String, byte: u8) {
    for digit in [byte >> 4, byte & 0xF] {
        text.push(char::from_digit(digit.into(), 16).unwrap_or('?').to_ascii_uppercase());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_column_fits_in_the_window() {
        assert!(column_offset(COLUMNS - 1) + LETTER * 2 <= 340 - 24);
        assert!(
            (1..COLUMNS).all(|column| column_offset(column) >= column_offset(column - 1) + LETTER * 2 + 2)
        );
        let mut text = String::new();
        push_hex(&mut text, 0x0A);
        push_hex(&mut text, 0xF1);
        assert_eq!(text, "0AF1");
    }
}
