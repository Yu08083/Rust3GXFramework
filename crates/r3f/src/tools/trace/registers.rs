use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::arm::{Registers, Target};
use crate::code;
use crate::controller::Key;
use crate::gfx::{Area, Color};
use crate::process::{Process, code_range, is_mapped};
use crate::tools::names;
use crate::tools::viewer::{self, View, explain};
use crate::ui::{Keyboard, List, MessageBox, draw_frame, is_closing, theme};

#[derive(Clone, Copy, PartialEq)]
enum Row {
    Register(usize),
    Flags,
    Caller(u32),
    Fraction(usize),
}

const FLAGS: [(&str, u32); 4] =
    [("N（負）", 31), ("Z（0、等しい）", 30), ("C（桁上がり）", 29), ("V（あふれ）", 28)];

pub fn describe_flags(cpsr: u32) -> String {
    let letter = |(name, bit): &(&str, u32)| {
        if cpsr >> bit & 1 != 0 { name.chars().next().unwrap_or('-') } else { '-' }
    };
    FLAGS.iter().map(letter).collect()
}

pub fn open(title: &str, registers: &mut Registers, stack: &[u32], changes: bool) {
    let Some(mut stage) = names::open_stage() else { return };
    let mut rows: Vec<Row> = (0..16).map(Row::Register).collect();
    rows.push(Row::Flags);
    rows.extend(return_addresses(stack).into_iter().map(Row::Caller));
    rows.extend((0..16).map(Row::Fraction));
    let mut list = List::default();
    loop {
        let input = stage.show(|top, bottom| {
            let theme = theme();
            let area = draw_frame(top, title, &[]);
            list.draw(top, area, rows.len(), |top, index, row| {
                const VALUE: usize = 48;
                const MEANING: usize = VALUE + 60;
                let (name, value, (meaning, color)) = rows[index].describe(registers);
                top.text(row.x, row.y, VALUE, &name, theme.hint);
                top.text(row.x + VALUE, row.y, MEANING - VALUE, &value, theme.text);
                let rest = Area { x: row.x + MEANING, width: row.width - MEANING, ..row };
                top.text(rest.x, rest.y, rest.width, &meaning, color);
            });
            let mut buttons = Vec::from([(Key::A, "その場所を見る")]);
            buttons.extend(changes.then_some((Key::Y, "変える")));
            buttons.push((Key::B, "戻る"));
            draw_frame(bottom, "", &buttons);
        });
        if stage.is_leaving(input) {
            return;
        }
        let selected = rows[list.selected];
        if input.is(Key::A) {
            let address = selected.address(registers);
            match address.filter(|address| is_mapped(*address, 1)) {
                Some(address) => viewer::open(address, View::guess(address)),
                None => MessageBox::show("この値は、アドレスではないようです。"),
            }
            if is_closing() {
                return;
            }
        } else if input.is(Key::Y) && changes {
            selected.change(registers);
        } else {
            list.handle(input.key, rows.len());
        }
    }
}

impl Row {
    fn describe(self, registers: &Registers) -> (String, String, (String, Color)) {
        let hint = theme().hint;
        match self {
            Self::Register(index) => {
                let value = registers.get(index);
                (Registers::NAMES[index].into(), format!("{value:08X}"), explain(value))
            }
            Self::Flags => ("フラグ".into(), describe_flags(registers.cpsr), ("比較の結果".into(), hint)),
            Self::Caller(address) => ("呼出元?".into(), format!("{address:08X}"), explain(address)),
            Self::Fraction(index) => {
                let value = registers.s[index];
                (format!("s{index}"), format!("{:08X}", value.to_bits()), (format!("{value}"), Color::Orange))
            }
        }
    }

    fn address(self, registers: &Registers) -> Option<u32> {
        match self {
            Self::Register(index) => Some(registers.get(index)),
            Self::Caller(address) => Some(address - 4),
            Self::Flags | Self::Fraction(_) => None,
        }
    }

    fn change(self, registers: &mut Registers) {
        const SP: usize = 13;
        match self {
            Self::Register(SP) => MessageBox::show("sp は変えられません。"),
            Self::Register(index) => {
                let keyboard = Keyboard::new(Registers::NAMES[index]).max_length(8);
                let old = format!("{:08X}", registers.get(index));
                if let Some(value) = keyboard.initial(old).open_hex() {
                    registers.set(index, value);
                }
            }
            Self::Flags => {
                let names = FLAGS.map(|(name, _)| name);
                if let Some(choice) = Keyboard::new("反対にするフラグ").choose(&names) {
                    registers.cpsr ^= 1 << FLAGS[choice].1;
                }
            }
            Self::Fraction(index) => {
                if let Some(value) = Keyboard::new(format!("s{index}")).open_float() {
                    registers.s[index] = value;
                }
            }
            Self::Caller(_) => MessageBox::show("スタックの値は、メモリビューアで変えられます。"),
        }
    }
}

pub fn return_addresses(words: &[u32]) -> Vec<u32> {
    const LIMIT: usize = 16;
    let code = code_range();
    let is_after_call = |address: &u32| {
        let call = address.wrapping_sub(4);
        address.is_multiple_of(4)
            && code.contains(&call)
            && code::visible(call).is_some_and(|word| is_call(word, call))
    };
    words.iter().copied().filter(is_after_call).take(LIMIT).collect()
}

pub fn caller(address: u32) -> u32 {
    let call = address.wrapping_sub(4);
    if code::visible(call).is_some_and(|word| is_call(word, call)) { call } else { address }
}

pub fn is_call(word: u32, address: u32) -> bool {
    let is_blx_register = word & 0x0FFF_FFF0 == 0x012F_FF30;
    is_blx_register || matches!(Target::of(word, address), Some(Target::Call(_)))
}

pub fn read_stack(sp: u32) -> Vec<u32> {
    const LIMIT: u32 = 2048;
    (sp..).step_by(4).take(LIMIT as usize).map_while(Process::read32).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_are_short() {
        assert_eq!(describe_flags(0x9000_0010), "N--V");
        assert_eq!(describe_flags(0x6000_0010), "-ZC-");
    }

    #[test]
    fn calls_are_recognized() {
        for word in [0xEB00_0010, 0x1BFF_FFFE, 0xE12F_FF33, 0xFA00_0000] {
            assert!(is_call(word, 0x0010_0000), "{word:08X}");
        }
        for word in [0xEA00_0010, 0xE12F_FF1E, 0xE92D_4010, 0xE59F_0010] {
            assert!(!is_call(word, 0x0010_0000), "{word:08X}");
        }
    }
}
