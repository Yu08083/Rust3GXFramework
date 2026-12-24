use super::Registers;
use super::relocate::{
    branch_offset, field, is_branch_exchange, is_data_processing, opcode, rotated_immediate, writes_pc,
};

const PC: u32 = 15;

pub(crate) fn next(word: u32, registers: &Registers, read: impl Fn(u32) -> Option<u32>) -> Option<u32> {
    let following = registers.pc.wrapping_add(4);
    let value = |index: u32| registers.operand(index);
    let branch = value(PC).wrapping_add(branch_offset(word));
    if word >> 28 == 0xF {
        let is_call = word >> 25 & 7 == 0b101;
        return Some(if is_call { branch.wrapping_add(word >> 23 & 2) | 1 } else { following });
    }
    if !passes(word, registers.cpsr) {
        return Some(following);
    }
    match word >> 25 & 7 {
        0b101 => Some(branch),
        0b000 if word & 0x90 != 0x90 && is_branch_exchange(word) => Some(value(field(word, 0))),
        _ if !writes_pc(word) => Some(following),
        0b000 | 0b001 if is_data_processing(word) => {
            let (first, second) = (value(field(word, 16)), second_operand(word, registers));
            let carry = registers.cpsr >> 29 & 1;
            let result = match opcode(word) {
                0b0000 => first & second,
                0b0001 => first ^ second,
                0b0010 => first.wrapping_sub(second),
                0b0011 => second.wrapping_sub(first),
                0b0100 => first.wrapping_add(second),
                0b0101 => first.wrapping_add(second).wrapping_add(carry),
                0b0110 => first.wrapping_sub(second).wrapping_sub(1 - carry),
                0b0111 => second.wrapping_sub(first).wrapping_sub(1 - carry),
                0b1100 => first | second,
                0b1101 => second,
                0b1110 => first & !second,
                _ => !second,
            };
            Some(result & !3)
        }
        0b010 | 0b011 => {
            let offset = if word >> 25 & 1 == 0 { word & 0xFFF } else { shifted(word, registers) };
            let is_added = word >> 23 & 1 != 0;
            let is_offset_first = word >> 24 & 1 != 0;
            let base = value(field(word, 16));
            read(match (is_offset_first, is_added) {
                (false, _) => base,
                (true, true) => base.wrapping_add(offset),
                (true, false) => base.wrapping_sub(offset),
            })
        }
        0b100 => {
            let (base, size) = (value(field(word, 16)), (word & 0xFFFF).count_ones() * 4);
            read(match word >> 23 & 3 {
                0b01 => base.wrapping_add(size - 4),
                0b11 => base.wrapping_add(size),
                0b00 => base,
                _ => base.wrapping_sub(4),
            })
        }
        _ => None,
    }
}

pub(crate) fn passes(word: u32, cpsr: u32) -> bool {
    let [negative, zero, carry, overflow] = [31, 30, 29, 28].map(|bit| cpsr >> bit & 1 != 0);
    let condition = word >> 28;
    let holds = match condition >> 1 {
        0 => zero,
        1 => carry,
        2 => negative,
        3 => overflow,
        4 => carry && !zero,
        5 => negative == overflow,
        6 => negative == overflow && !zero,
        _ => return true,
    };
    holds != (condition & 1 != 0)
}

fn second_operand(word: u32, registers: &Registers) -> u32 {
    if word >> 25 & 1 != 0 { rotated_immediate(word) } else { shifted(word, registers) }
}

pub(super) fn shifted(word: u32, registers: &Registers) -> u32 {
    let value = registers.operand(field(word, 0));
    let is_by_register = word >> 25 & 1 == 0 && word >> 4 & 1 != 0;
    let amount = if is_by_register { registers.operand(field(word, 8)) & 0xFF } else { word >> 7 & 0x1F };
    match (word >> 5 & 3, amount) {
        (0b01, 0) if !is_by_register => 0,
        (0b10, 0) if !is_by_register => (value as i32 >> 31) as u32,
        (0b11, 0) if !is_by_register => value >> 1 | (registers.cpsr >> 29 & 1) << 31,
        (0b00, amount) => value.checked_shl(amount).unwrap_or(0),
        (0b01, amount) => value.checked_shr(amount).unwrap_or(0),
        (0b10, amount) => (value as i32 >> amount.min(31)) as u32,
        (_, amount) => value.rotate_right(amount & 31),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: u32 = 0x0010_0000;
    const SP: u32 = 0x0800_0000;
    const CARRY: u32 = 1 << 29;
    const ZERO: u32 = 1 << 30;

    fn registers() -> Registers {
        let r = core::array::from_fn(|index| index as u32 * 0x100);
        Registers { s: [0.0; 16], cpsr: 0, fpscr: 0, sp: SP, r, lr: 0x0020_0000, pc: START }
    }

    fn run(word: u32, cpsr: u32) -> Option<u32> {
        next(word, &Registers { cpsr, ..registers() }, |address| Some(address | 0x8000_0000))
    }

    #[test]
    fn ordinary_instructions_go_on() {
        for word in [0xE92D_4010, 0xE084_0001, 0xF5D0_F000, 0xE311_F001, 0xEF00_0032, 0xE320_F000] {
            assert_eq!(run(word, 0), Some(START + 4), "{word:08X}");
        }
    }

    #[test]
    fn branches_depend_on_the_condition() {
        assert_eq!(run(0xEB00_0010, 0), Some(START + 0x48));
        assert_eq!(run(0x0A00_0010, 0), Some(START + 4));
        assert_eq!(run(0x0A00_0010, ZERO), Some(START + 0x48));
        assert_eq!(run(0x1A00_0010, ZERO), Some(START + 4));
        assert_eq!(run(0x8A00_0010, CARRY), Some(START + 0x48));
        assert_eq!(run(0x8A00_0010, CARRY | ZERO), Some(START + 4));
        assert_eq!(run(0xFB00_0000, 0), Some(START + 11), "blx（Thumb）");
    }

    #[test]
    fn every_way_out_of_a_function_is_followed() {
        assert_eq!(run(0xE12F_FF1E, 0), Some(0x0020_0000));
        assert_eq!(run(0xE12F_FF33, 0), Some(0x300));
        assert_eq!(run(0xE1A0_F00E, 0), Some(0x0020_0000));
        assert_eq!(run(0xE8BD_8010, 0), Some((SP + 4) | 0x8000_0000));
        assert_eq!(run(0xE49D_F004, 0), Some(SP | 0x8000_0000));
        assert_eq!(run(0xE595_F010, 0), Some(0x510 | 0x8000_0000));
        assert_eq!(run(0xE51F_F004, 0), Some((START + 4) | 0x8000_0000));
    }

    #[test]
    fn jump_tables_are_followed() {
        assert_eq!(run(0x979F_F101, ZERO), Some((START + 8 + 0x400) | 0x8000_0000));
        assert_eq!(run(0x979F_F101, CARRY), Some(START + 4));
        assert_eq!(run(0x908F_F102, ZERO), Some(START + 8 + 0x800));
    }

    #[test]
    fn unreadable_destinations_are_unknown() {
        assert_eq!(next(0xE8BD_8010, &registers(), |_| None), None);
    }
}
