use alloc::vec::Vec;
use core::ops::Range;

pub(crate) const JUMP_TO_NEXT_WORD: u32 = 0xE51F_F004;

const ALWAYS: u32 = 0xE000_0000;
const UNCONDITIONAL_SPACE: u32 = 0xF000_0000;
const PC: u32 = 15;
const NOP: u32 = 0xE320_F000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum RelocateError {
    Unsupported { word: u32 },
    TooShort,
}

#[derive(Clone, Copy, PartialEq)]
enum Flow {
    Continues,
    Leaves,
}

pub(crate) fn relocate(
    address: u32,
    original: &[u32],
    read: impl Fn(u32) -> Option<u32>,
) -> Result<Vec<u32>, RelocateError> {
    let end = address + size_of_val(original) as u32;
    if original.first() == Some(&JUMP_TO_NEXT_WORD) {
        return Ok(Vec::from([JUMP_TO_NEXT_WORD, read(address + 4).unwrap_or(end)]));
    }

    let mut output = Output { overwritten: address..end, ..Output::default() };
    for (word, address) in original.iter().zip((address..).step_by(4)) {
        let flow = output.translate(*word, address, &read)?;
        if flow == Flow::Leaves && address + 4 < end {
            return Err(RelocateError::TooShort);
        }
    }
    output.code.extend([JUMP_TO_NEXT_WORD, end]);
    Ok(output.finish())
}

#[derive(Default)]
struct Output {
    overwritten: Range<u32>,
    code: Vec<u32>,
    pool: Vec<u32>,
    pool_users: Vec<PoolUser>,
}

struct PoolUser {
    code_index: usize,
    pool_index: usize,
    unit: u32,
}

impl Output {
    fn push_pool_load(&mut self, instruction: u32, values: &[u32], unit: u32) {
        self.pool_users.push(PoolUser { code_index: self.code.len(), pool_index: self.pool.len(), unit });
        self.code.push(instruction);
        self.pool.extend(values);
    }

    fn push_load_constant(&mut self, condition: u32, register: u32, value: u32) {
        const LDR_FROM_PC: u32 = 0x059F_0000;
        self.push_pool_load(condition | LDR_FROM_PC | register << 12, &[value], 1);
    }

    fn finish(mut self) -> Vec<u32> {
        let pool_start = self.code.len();
        for user in &self.pool_users {
            let distance = (pool_start + user.pool_index - user.code_index) * 4 - 8;
            self.code[user.code_index] |= distance as u32 / user.unit;
        }
        self.code.extend(self.pool);
        self.code
    }

    fn translate(
        &mut self,
        word: u32,
        address: u32,
        read: &impl Fn(u32) -> Option<u32>,
    ) -> Result<Flow, RelocateError> {
        let unsupported = Err(RelocateError::Unsupported { word });
        let pc = address.wrapping_add(8);
        let condition = word & 0xF000_0000;
        let leaves = |is_jump: bool| {
            if is_jump && condition == ALWAYS { Flow::Leaves } else { Flow::Continues }
        };

        if condition == UNCONDITIONAL_SPACE {
            return match word >> 24 & 0xF {
                0xA | 0xB => {
                    let half = word >> 23 & 2;
                    let target = pc.wrapping_add(branch_offset(word)).wrapping_add(half) | 1;
                    self.push_call(ALWAYS, target);
                    Ok(Flow::Continues)
                }
                0x5 | 0x7 if word >> 20 & 0x7 == 0b101 => {
                    self.code.push(if field(word, 16) == PC { NOP } else { word });
                    Ok(Flow::Continues)
                }
                _ => unsupported,
            };
        }

        match word >> 25 & 7 {
            0b101 => {
                let target = pc.wrapping_add(branch_offset(word));
                let returns_into_overwritten_code =
                    self.overwritten.contains(&target) && self.overwritten.len() > 4;
                let is_call = word >> 24 & 1 != 0;
                if is_call {
                    self.push_call(condition, target);
                    Ok(Flow::Continues)
                } else if returns_into_overwritten_code {
                    unsupported
                } else {
                    self.push_load_constant(condition, PC, target);
                    Ok(leaves(true))
                }
            }

            0b001 if is_data_processing(word) && reads_first_operand(word) && field(word, 16) == PC => {
                const SUB: u32 = 0b0010;
                const ADD: u32 = 0b0100;
                let value = match opcode(word) {
                    ADD => pc.wrapping_add(rotated_immediate(word)),
                    SUB => pc.wrapping_sub(rotated_immediate(word)),
                    _ => return unsupported,
                };
                let register = field(word, 12);
                if register == PC || sets_flags(word) {
                    return unsupported;
                }
                self.push_load_constant(condition, register, value);
                Ok(Flow::Continues)
            }

            0b010 if field(word, 16) == PC => {
                const FORM: u32 = 0x0F7F_0000;
                const LDR_LITERAL: u32 = 0x051F_0000;
                if word & FORM != LDR_LITERAL {
                    return unsupported;
                }
                let source = offset_address(word, pc, word & 0xFFF);
                let Some(value) = read(source).filter(|_| source.is_multiple_of(4)) else {
                    return unsupported;
                };
                let register = field(word, 12);
                self.push_load_constant(condition, register, value);
                Ok(leaves(register == PC))
            }

            0b110 if field(word, 16) == PC => {
                const FORM: u32 = 0x0F3F_0E00;
                const VLDR_LITERAL: u32 = 0x0D1F_0A00;
                if word & FORM != VLDR_LITERAL {
                    return unsupported;
                }
                let source = offset_address(word, pc, (word & 0xFF) * 4);
                let is_double = word >> 8 & 1 != 0;
                let addresses = [source, source + 4].into_iter().take(1 + is_double as usize);
                let Some(values) = addresses.map(read).collect::<Option<Vec<u32>>>() else {
                    return unsupported;
                };
                const ADD_OFFSET: u32 = 1 << 23;
                self.push_pool_load(word & !0xFF | ADD_OFFSET, &values, 4);
                Ok(Flow::Continues)
            }

            0b000 if word & 0x0FFF_0FFF == 0x01A0_000F && field(word, 12) != PC => {
                self.push_load_constant(condition, field(word, 12), pc);
                Ok(Flow::Continues)
            }

            _ if reads_pc(word) => unsupported,
            _ => {
                self.code.push(word);
                Ok(leaves(writes_pc(word)))
            }
        }
    }

    fn push_call(&mut self, condition: u32, target: u32) {
        const ADD_LR_PC_0: u32 = 0x028F_E000;
        self.code.push(condition | ADD_LR_PC_0);
        self.push_load_constant(condition, PC, target);
    }
}

pub(super) fn field(word: u32, shift: u32) -> u32 {
    word >> shift & 0xF
}

pub(super) fn opcode(word: u32) -> u32 {
    word >> 21 & 0xF
}

fn sets_flags(word: u32) -> bool {
    word >> 20 & 1 != 0
}

pub(super) fn branch_offset(word: u32) -> u32 {
    ((word << 8) as i32 >> 6) as u32
}

fn offset_address(word: u32, pc: u32, distance: u32) -> u32 {
    let adds = word >> 23 & 1 != 0;
    if adds { pc.wrapping_add(distance) } else { pc.wrapping_sub(distance) }
}

pub(super) fn rotated_immediate(word: u32) -> u32 {
    (word & 0xFF).rotate_right(field(word, 8) * 2)
}

pub(super) fn is_data_processing(word: u32) -> bool {
    opcode(word) & 0b1100 != 0b1000 || sets_flags(word)
}

fn reads_first_operand(word: u32) -> bool {
    opcode(word) & 0b1101 != 0b1101
}

fn reads_pc(word: u32) -> bool {
    let first = field(word, 16) == PC;
    let destination = field(word, 12) == PC;
    let last = field(word, 0) == PC;
    let bit4 = word >> 4 & 1 != 0;
    let bit7 = word >> 7 & 1 != 0;
    let is_load = word >> 20 & 1 != 0;

    match word >> 25 & 7 {
        0b000 if bit4 && bit7 => word >> 5 & 3 != 0 && (first || (!is_immediate_offset(word) && last)),
        0b000 if !is_data_processing(word) => last && is_branch_exchange(word),
        0b000 => {
            let shifts_by_register = bit4 && field(word, 8) == PC;
            last || shifts_by_register || (reads_first_operand(word) && first)
        }
        0b001 => is_data_processing(word) && reads_first_operand(word) && first,
        0b010 => first || (!is_load && destination),
        0b011 => !bit4 && (first || last || (!is_load && destination)),
        0b100 => first || (!is_load && word >> 15 & 1 != 0),
        0b110 => first,
        0b111 => false,
        _ => true,
    }
}

pub(super) fn is_immediate_offset(word: u32) -> bool {
    word >> 22 & 1 != 0
}

pub(super) fn is_branch_exchange(word: u32) -> bool {
    word & 0x0FFF_FF00 == 0x012F_FF00 && matches!(word >> 4 & 0xF, 1..=3)
}

pub(crate) fn writes_pc(word: u32) -> bool {
    let destination = field(word, 12) == PC;
    let is_load = word >> 20 & 1 != 0;
    let bit4_and_7 = word & 0x90 == 0x90;

    match word >> 25 & 7 {
        0b000 if bit4_and_7 => false,
        0b000 if !is_data_processing(word) => is_branch_exchange(word) && word >> 4 & 0xF != 3,
        0b000 | 0b001 => {
            let is_compare = opcode(word) & 0b1100 == 0b1000;
            is_data_processing(word) && !is_compare && destination
        }
        0b010 => is_load && destination,
        0b011 => word >> 4 & 1 == 0 && is_load && destination,
        0b100 => is_load && word >> 15 & 1 != 0,
        _ => false,
    }
}

pub(crate) fn leaves_function(word: u32) -> bool {
    word & 0xF000_0000 == ALWAYS && word >> 25 & 7 != 0b101 && writes_pc(word)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ADDRESS: u32 = 0x0010_0000;
    const PUSH_R4_LR: u32 = 0xE92D_4010;
    const MOV_R0_1: u32 = 0xE3A0_0001;
    const BX_LR: u32 = 0xE12F_FF1E;

    fn run(first: u32, second: u32) -> Result<Vec<u32>, RelocateError> {
        relocate(ADDRESS, &[first, second], |address| Some(address ^ 0xFFFF_0000))
    }

    fn assert_unsupported(word: u32) {
        assert_eq!(run(word, MOV_R0_1), Err(RelocateError::Unsupported { word }), "{word:08X}");
    }

    #[test]
    fn ordinary_code_is_copied() {
        assert_eq!(
            run(PUSH_R4_LR, MOV_R0_1).unwrap(),
            [PUSH_R4_LR, MOV_R0_1, JUMP_TO_NEXT_WORD, ADDRESS + 8]
        );
    }

    #[test]
    fn conditional_branch_becomes_a_conditional_load() {
        let code = run(PUSH_R4_LR, 0x1A00_0040).unwrap();
        assert_eq!(code, [PUSH_R4_LR, 0x159F_F004, JUMP_TO_NEXT_WORD, ADDRESS + 8, ADDRESS + 4 + 8 + 0x100]);
    }

    #[test]
    fn call_returns_into_the_new_code() {
        let code = run(0xEBFF_FFC0, MOV_R0_1).unwrap();
        assert_eq!(code[..3], [0xE28F_E000, 0xE59F_F008, MOV_R0_1]);
        assert_eq!(code[3..], [JUMP_TO_NEXT_WORD, ADDRESS + 8, ADDRESS + 8 - 0x100]);
    }

    #[test]
    fn conditional_call_keeps_its_condition() {
        let code = run(0x1B00_0010, MOV_R0_1).unwrap();
        assert_eq!(code[..2], [0x128F_E000, 0x159F_F008]);
        assert_eq!(code[5], ADDRESS + 8 + 0x40);
    }

    #[test]
    fn literal_load_reads_a_captured_value() {
        let code = run(0xE59F_3010, MOV_R0_1).unwrap();
        assert_eq!(code[0], 0xE59F_3008);
        assert_eq!(code[4], (ADDRESS + 8 + 16) ^ 0xFFFF_0000);
    }

    #[test]
    fn double_precision_literal_keeps_both_words() {
        let code = run(0xED1F_0B02, MOV_R0_1).unwrap();
        assert_eq!(code[0], 0xED9F_0B02);
        assert_eq!(code[4..], [ADDRESS ^ 0xFFFF_0000, (ADDRESS + 4) ^ 0xFFFF_0000]);
    }

    #[test]
    fn address_calculation_becomes_a_constant() {
        assert_eq!(*run(0xE28F_0008, MOV_R0_1).unwrap().last().unwrap(), ADDRESS + 16);
        assert_eq!(*run(0xE24F_1C01, MOV_R0_1).unwrap().last().unwrap(), ADDRESS + 8 - 0x100);
    }

    #[test]
    fn an_existing_jump_can_be_hooked_again() {
        let jump = [JUMP_TO_NEXT_WORD, 0x0700_1234];
        let read = |address| (address == ADDRESS + 4).then_some(jump[1]);
        for length in [1, 2] {
            assert_eq!(relocate(ADDRESS, &jump[..length], read).unwrap(), jump);
        }
    }

    #[test]
    fn a_single_instruction_can_be_moved() {
        let run = |word| relocate(ADDRESS, &[word], Some);
        assert_eq!(run(PUSH_R4_LR).unwrap(), [PUSH_R4_LR, JUMP_TO_NEXT_WORD, ADDRESS + 4]);
        assert_eq!(run(BX_LR).unwrap()[0], BX_LR, "抜ける命令でもよい");
        assert_eq!(*run(0xEAFF_FFFE).unwrap().last().unwrap(), ADDRESS);
        assert_eq!(*run(0xE1A0_E00F).unwrap().last().unwrap(), ADDRESS + 8);
    }

    #[test]
    fn loops_into_the_overwritten_words_are_rejected() {
        let word = 0x1AFF_FFFD;
        for address in [ADDRESS, ADDRESS + 4] {
            let result = relocate(address, &[PUSH_R4_LR, word], Some);
            assert_eq!(result, Err(RelocateError::Unsupported { word }));
        }
    }

    #[test]
    fn functions_shorter_than_two_instructions_are_rejected() {
        assert_eq!(run(BX_LR, MOV_R0_1), Err(RelocateError::TooShort));
        for word in [0xEA00_0040, 0xE1A0_F00E, 0xE8BD_8000] {
            assert_eq!(run(word, MOV_R0_1), Err(RelocateError::TooShort), "{word:08X}");
        }
        assert!(run(MOV_R0_1, BX_LR).is_ok());
        assert!(run(0x012F_FF1E, MOV_R0_1).is_ok());
    }

    #[test]
    fn instructions_that_read_pc_are_rejected() {
        assert_unsupported(0xE08F_0001);
        assert_unsupported(0x979F_F100);
        assert_unsupported(0xE1DF_00B4);
        assert_unsupported(0xE58F_0004);
        assert_unsupported(0xE5DF_0004);
        assert_unsupported(0xE92D_8000);
        assert_unsupported(0xE28F_F004);
        assert_unsupported(0xEAFF_FFFE);
    }

    #[test]
    fn similar_looking_instructions_are_copied() {
        for word in [
            0xE10F_0000,
            0xE129_F000,
            0xE16F_0F11,
            0xE6EF_0070,
            0xE320_F000,
            0xE3E0_0000,
            0xEEF1_FA10,
            0xE190_0F9F,
            0xEC51_0B10,
            0xE12F_FF33,
        ] {
            assert_eq!(run(word, MOV_R0_1).unwrap()[0], word, "{word:08X}");
        }
    }
}
