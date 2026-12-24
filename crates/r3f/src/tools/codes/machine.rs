use alloc::vec::Vec;
use core::fmt;

pub type Line = [u32; 2];

pub trait World {
    fn read8(&mut self, address: u32) -> Option<u8>;
    fn read16(&mut self, address: u32) -> Option<u16>;
    fn read32(&mut self, address: u32) -> Option<u32>;
    fn write8(&mut self, address: u32, value: u8) -> bool;
    fn write16(&mut self, address: u32, value: u16) -> bool;
    fn write32(&mut self, address: u32, value: u32) -> bool;
    fn write_bytes(&mut self, address: u32, bytes: &[u8]) -> bool;
    fn copy(&mut self, from: u32, to: u32, size: u32) -> bool;
    fn find(&mut self, start: u32, size: u32, pattern: &[u8]) -> Option<u32>;
    fn are_keys_down(&mut self, keys: u32) -> bool;
    fn touch(&mut self) -> Option<(u32, u32)>;
    fn random(&mut self) -> u32;
    fn run_native(&mut self, code: &[u32], registers: &mut Registers);
}

#[derive(Clone, Copy, Default, Debug)]
#[repr(C)]
pub struct Registers {
    pub offsets: [u32; 2],
    pub data: [u32; 2],
    pub storage: [u32; 2],
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stop {
    BadAddress(u32),
    Unknown(Line),
    Truncated,
    TooLong,
}

impl fmt::Display for Stop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadAddress(address) => write!(f, "{address:08X} は読み書きできません"),
            Self::Unknown([first, second]) => write!(f, "知らないコードです：{first:08X} {second:08X}"),
            Self::Truncated => f.write_str("コードが途中で終わっています"),
            Self::TooLong => f.write_str("繰り返しが多すぎるので、途中でやめました"),
        }
    }
}

#[derive(Clone, Copy)]
enum Block {
    If { is_met: bool },
    Loop { start: usize, left: u32 },
}

#[derive(Clone, Copy)]
enum Mode {
    MemoryAndImmediate,
    MemoryAndData,
    DataAndImmediate,
    StorageAndImmediate,
    DataAndStorage,
}

struct Machine<'a, W> {
    lines: &'a [Line],
    next: usize,
    world: &'a mut W,
    registers: Registers,
    active_offset: usize,
    active_data: usize,
    active_storage: usize,
    is_float: [bool; 2],
    is_float_arithmetic: bool,
    mode: Mode,
    blocks: Vec<Block>,
}

pub fn run(lines: &[Line], storage: &mut [u32; 2], world: &mut impl World) -> Result<(), Stop> {
    const LIMIT: u32 = 500_000;

    let mut machine = Machine {
        lines,
        next: 0,
        world,
        registers: Registers { storage: *storage, ..Registers::default() },
        active_offset: 0,
        active_data: 0,
        active_storage: 0,
        is_float: [false; 2],
        is_float_arithmetic: false,
        mode: Mode::MemoryAndImmediate,
        blocks: Vec::new(),
    };
    let mut result = Ok(());
    let mut steps = 0;
    while let Some(line) = machine.lines.get(machine.next) {
        machine.next += 1;
        steps += 1;
        result = if steps > LIMIT { Err(Stop::TooLong) } else { machine.step(*line) };
        if result.is_err() {
            break;
        }
    }
    *storage = machine.registers.storage;
    result
}

impl<W: World> Machine<'_, W> {
    fn step(&mut self, [first, second]: Line) -> Result<(), Stop> {
        let (kind, argument) = (first >> 28, first & 0x0FFF_FFFF);
        if !self.is_running() {
            return self.skip([first, second]);
        }
        let address = argument.wrapping_add(self.registers.offsets[self.active_offset]);
        match kind {
            0x0 => self.write32(address, second),
            0x1 => self.write16(address, second as u16),
            0x2 => self.write8(address, second as u8),
            0x3..=0x6 => {
                let is_met = self.compare32(kind - 0x3, address, second)?;
                self.blocks.push(Block::If { is_met });
                Ok(())
            }
            0x7..=0xA => {
                let is_met = self.compare16(kind - 0x7, address, second)?;
                self.blocks.push(Block::If { is_met });
                Ok(())
            }
            0xB => {
                self.registers.offsets[self.active_offset] = self.read32(address)?;
                Ok(())
            }
            0xC => {
                let count = match argument >> 24 {
                    0 => second,
                    1 => self.registers.data[0],
                    2 => self.registers.data[1],
                    _ => return Err(Stop::Unknown([first, second])),
                };
                self.blocks.push(Block::Loop { start: self.next, left: count });
                Ok(())
            }
            0xD => self.special(first, second),
            0xE => {
                let bytes = self.take_bytes(second)?;
                self.check(address, |world| world.write_bytes(address, &bytes))
            }
            _ => self.calculate(first, second),
        }
    }

    fn is_running(&self) -> bool {
        !self
            .blocks
            .iter()
            .any(|block| matches!(block, Block::If { is_met: false } | Block::Loop { left: 0, .. }))
    }

    fn skip(&mut self, line: Line) -> Result<(), Stop> {
        let [first, second] = line;
        match first >> 24 {
            0x30..=0xAF | 0xDD | 0xDE => self.blocks.push(Block::If { is_met: false }),
            0xC0..=0xC2 => self.blocks.push(Block::Loop { start: self.next, left: 0 }),
            0xD0 if second == 0 => self.end_condition(),
            0xD1 => self.end_loop(),
            0xD2 if second == 0 => self.end_all(),
            0xE0..=0xEF => self.next += lines_for(second),
            0xF0 if first == NATIVE => self.next += lines_for(second),
            0xFE => {
                self.next += lines_for(first & 0xFFFF);
                self.blocks.push(Block::If { is_met: false });
            }
            _ => {}
        }
        Ok(())
    }

    fn operands(
        &mut self,
        memory: impl FnOnce(&mut Self) -> Result<u32, Stop>,
        immediate: u32,
    ) -> Result<(u32, u32), Stop> {
        let data = self.registers.data[self.active_data];
        let storage = self.registers.storage[self.active_storage];
        Ok(match self.mode {
            Mode::MemoryAndImmediate => (memory(self)?, immediate),
            Mode::MemoryAndData => (memory(self)?, data),
            Mode::DataAndImmediate => (data, immediate),
            Mode::StorageAndImmediate => (storage, immediate),
            Mode::DataAndStorage => (data, storage),
        })
    }

    fn compare32(&mut self, condition: u32, address: u32, immediate: u32) -> Result<bool, Stop> {
        let (subject, reference) = self.operands(|machine| machine.read32(address), immediate)?;
        let uses_data = !matches!(self.mode, Mode::MemoryAndImmediate | Mode::StorageAndImmediate);
        if uses_data && self.is_float[self.active_data] {
            return Ok(is_met(condition, f32::from_bits(reference), f32::from_bits(subject)));
        }
        Ok(is_met(condition, reference, subject))
    }

    fn compare16(&mut self, condition: u32, address: u32, second: u32) -> Result<bool, Stop> {
        let read = |machine: &mut Self| {
            machine.world.read16(address).map(u32::from).ok_or(Stop::BadAddress(address))
        };
        let (subject, reference) = self.operands(read, second & 0xFFFF)?;
        let mask = !(second >> 16) & 0xFFFF;
        Ok(is_met(condition, reference & 0xFFFF, subject & mask))
    }

    fn end_condition(&mut self) {
        match self.blocks.last() {
            Some(Block::If { .. }) => {
                self.blocks.pop();
            }
            Some(Block::Loop { .. }) => self.end_loop(),
            None => {}
        }
    }

    fn end_loop(&mut self) {
        let Some(index) = self.blocks.iter().rposition(|block| matches!(block, Block::Loop { .. })) else {
            return;
        };
        self.blocks.truncate(index + 1);
        if let Some(Block::Loop { start, left }) = self.blocks.last_mut()
            && *left > 1
        {
            *left -= 1;
            self.next = *start;
        } else {
            self.blocks.pop();
        }
    }

    fn end_all(&mut self) {
        let is_looping = |block: &Block| matches!(block, Block::Loop { left, .. } if *left > 1);
        while let Some(index) = self.blocks.iter().rposition(|block| matches!(block, Block::Loop { .. })) {
            self.blocks.truncate(index + 1);
            let is_looping = self.blocks.last().is_some_and(is_looping);
            self.end_loop();
            if is_looping {
                return;
            }
        }
        self.blocks.clear();
        self.registers.offsets[self.active_offset] = 0;
        self.registers.data[self.active_data] = 0;
    }

    fn special(&mut self, first: u32, second: u32) -> Result<(), Stop> {
        let unknown = Err(Stop::Unknown([first, second]));
        let selected = match first & 0xFF_FFFF {
            0 => Some(self.active_data),
            1 => Some(0),
            2 => Some(1),
            _ => None,
        };
        let offset = self.registers.offsets[self.active_offset];
        let address = second.wrapping_add(offset);
        match (first >> 24 & 0xF, selected) {
            (0x0, _) if second == 0 => self.end_condition(),
            (0x0, _) if second == 1 => self.leave_loop(),
            (0x1, _) => self.end_loop(),
            (0x2, _) if second == 0 => self.end_all(),
            (0x2, _) if second == 1 => self.next = self.lines.len(),
            (0x3, _) if first & 0xFF_FFFF <= 1 => self.registers.offsets[first as usize & 1] = second,
            (0x4, Some(index)) if first & 3 != 0 => {
                let [one, two] = self.registers.data;
                self.registers.data[index] = one.wrapping_add(two).wrapping_add(second);
            }
            (0x4, Some(index)) => {
                let data = self.registers.data[index];
                self.registers.data[index] = if self.is_float[index] {
                    (f32::from_bits(data) + f32::from_bits(second)).to_bits()
                } else {
                    data.wrapping_add(second)
                };
            }
            (0x5, Some(index)) => self.registers.data[index] = second,
            (0x6, Some(index)) => {
                self.write32(address, self.registers.data[index])?;
                self.registers.offsets[self.active_offset] = offset.wrapping_add(4);
            }
            (0x7, Some(index)) => {
                self.write16(address, self.registers.data[index] as u16)?;
                self.registers.offsets[self.active_offset] = offset.wrapping_add(2);
            }
            (0x8, Some(index)) => {
                self.write8(address, self.registers.data[index] as u8)?;
                self.registers.offsets[self.active_offset] = offset.wrapping_add(1);
            }
            (0x9, Some(index)) => self.registers.data[index] = self.read32(address)?,
            (0xA, Some(index)) => {
                let value = self.world.read16(address).ok_or(Stop::BadAddress(address))?;
                self.registers.data[index] = value.into();
            }
            (0xB, Some(index)) => {
                let value = self.world.read8(address).ok_or(Stop::BadAddress(address))?;
                self.registers.data[index] = value.into();
            }
            (0xC, _) => self.registers.offsets[self.active_offset] = offset.wrapping_add(second),
            (0xD, _) => {
                let is_met = self.world.are_keys_down(second);
                self.blocks.push(Block::If { is_met });
            }
            (0xE, _) if first & 0xFF_FFFF <= 1 => {
                let (largest, smallest) = (second >> 16, second & 0xFFFF);
                let is_met = self.world.touch().is_some_and(|(x, y)| {
                    let position = if first & 1 == 0 { x } else { y };
                    (smallest..=largest).contains(&position)
                });
                self.blocks.push(Block::If { is_met });
            }
            (0xF, _) => return self.set_up(first, second),
            _ => return unknown,
        }
        Ok(())
    }

    fn leave_loop(&mut self) {
        if let Some(Block::Loop { left, .. }) =
            self.blocks.iter_mut().rfind(|block| matches!(block, Block::Loop { .. }))
        {
            *left = 0;
        }
    }

    fn set_up(&mut self, first: u32, second: u32) -> Result<(), Stop> {
        let registers = &mut self.registers;
        let index = second as usize & 1;
        match (first, second) {
            (0xDFFF_FFFF, 0..=4) => {
                self.mode = [
                    Mode::MemoryAndImmediate,
                    Mode::MemoryAndData,
                    Mode::DataAndImmediate,
                    Mode::StorageAndImmediate,
                    Mode::DataAndStorage,
                ][second as usize];
            }
            (0xDFFF_FFFE, 0x00 | 0x01) => self.is_float[self.active_data] = second == 1,
            (0xDFFF_FFFE, 0x10) => {
                let data = &mut registers.data[self.active_data];
                *data = f32::from_bits(*data) as i32 as u32;
                self.is_float[self.active_data] = false;
            }
            (0xDFFF_FFFE, 0x11) => {
                let data = &mut registers.data[self.active_data];
                *data = (*data as i32 as f32).to_bits();
                self.is_float[self.active_data] = true;
            }
            (0xDF00_0000, 0 | 1) => self.active_offset = index,
            (0xDF00_0001, 0 | 1) => self.active_data = index,
            (0xDF00_0002, 0 | 1) => self.active_storage = index,
            (0xDF00_0000, 0x1_0000 | 0x1_0001) => registers.offsets[index ^ 1] = registers.offsets[index],
            (0xDF00_0001, 0x1_0000 | 0x1_0001) => registers.data[index ^ 1] = registers.data[index],
            (0xDF00_0002, 0x1_0000 | 0x1_0001) => registers.data[index] = registers.storage[index],
            (0xDF00_0000, 0x2_0000 | 0x2_0001) => registers.data[index] = registers.offsets[index],
            (0xDF00_0001, 0x2_0000 | 0x2_0001) => registers.offsets[index] = registers.data[index],
            (0xDF00_0002, 0x2_0000 | 0x2_0001) => registers.storage[index] = registers.data[index],
            _ => return Err(Stop::Unknown([first, second])),
        }
        Ok(())
    }

    fn calculate(&mut self, first: u32, second: u32) -> Result<(), Stop> {
        let argument = first & 0xFF_FFFF;
        let address = argument.wrapping_add(self.registers.offsets[self.active_offset]);
        let data = self.registers.data[self.active_data];
        let is_float = self.is_float[self.active_data];
        let kind = first >> 24 & 0xF;
        let result = match kind {
            0x0 if first == NATIVE => {
                let size = lines_for(second);
                let end = self.next + size;
                let code = self.lines.get(self.next..end).ok_or(Stop::Truncated)?;
                self.next = end;
                self.world.run_native(code.as_flattened(), &mut self.registers);
                return Ok(());
            }
            0x0 if first == 0xF000_0001 => {
                self.is_float_arithmetic = second != 0;
                return Ok(());
            }
            0x1..=0x3 => {
                let operation = [Operation::Add, Operation::Multiply, Operation::Divide][kind as usize - 1];
                let value = self.read32(address)?;
                return self.write32(address, operation.apply(value, second, self.is_float_arithmetic));
            }
            0x4 => Operation::Multiply.apply(data, second, is_float),
            0x5 => Operation::Divide.apply(data, second, is_float),
            0x6 => data & second,
            0x7 => data | second,
            0x8 => data ^ second,
            0x9 => !data,
            0xA => data.checked_shl(second).unwrap_or(0),
            0xB => data.checked_shr(second).unwrap_or(0),
            0xC => {
                let [to, from] = self.registers.offsets;
                return self.check(from, |world| world.copy(from, to, second));
            }
            0xE => {
                let pattern = self.take_bytes(first & 0xFFFF)?;
                let start = self.registers.offsets[self.active_offset];
                let found = self.world.find(start, second, &pattern);
                if let Some(address) = found {
                    self.registers.offsets[self.active_offset] = address;
                }
                self.blocks.push(Block::If { is_met: found.is_some() });
                return Ok(());
            }
            0xF => {
                let range = second.saturating_sub(argument).wrapping_add(1);
                let random = self.world.random();
                argument.wrapping_add(if range == 0 { random } else { random % range })
            }
            _ => return Err(Stop::Unknown([first, second])),
        };
        self.registers.data[self.active_data] = result;
        Ok(())
    }

    fn take_bytes(&mut self, size: u32) -> Result<Vec<u8>, Stop> {
        let end = self.next + lines_for(size);
        let lines = self.lines.get(self.next..end).ok_or(Stop::Truncated)?;
        self.next = end;
        let mut bytes: Vec<u8> = lines.as_flattened().iter().flat_map(|word| word.to_le_bytes()).collect();
        bytes.truncate(size as usize);
        Ok(bytes)
    }

    fn check(&mut self, address: u32, access: impl FnOnce(&mut W) -> bool) -> Result<(), Stop> {
        if access(self.world) { Ok(()) } else { Err(Stop::BadAddress(address)) }
    }

    fn read32(&mut self, address: u32) -> Result<u32, Stop> {
        self.world.read32(address).ok_or(Stop::BadAddress(address))
    }

    fn write32(&mut self, address: u32, value: u32) -> Result<(), Stop> {
        self.check(address, |world| world.write32(address, value))
    }

    fn write16(&mut self, address: u32, value: u16) -> Result<(), Stop> {
        self.check(address, |world| world.write16(address, value))
    }

    fn write8(&mut self, address: u32, value: u8) -> Result<(), Stop> {
        self.check(address, |world| world.write8(address, value))
    }
}

const NATIVE: u32 = 0xF0F0_0000;

fn lines_for(size: u32) -> usize {
    (size as usize).div_ceil(8)
}

fn is_met<T: PartialOrd>(condition: u32, reference: T, subject: T) -> bool {
    match condition {
        0 => reference > subject,
        1 => reference < subject,
        2 => reference == subject,
        _ => reference != subject,
    }
}

#[derive(Clone, Copy)]
enum Operation {
    Add,
    Multiply,
    Divide,
}

impl Operation {
    fn apply(self, value: u32, operand: u32, is_float: bool) -> u32 {
        if is_float {
            let (left, right) = (f32::from_bits(value), f32::from_bits(operand));
            let result = match self {
                Self::Add => left + right,
                Self::Multiply => left * right,
                Self::Divide if right == 0.0 => left,
                Self::Divide => left / right,
            };
            return result.to_bits();
        }
        match self {
            Self::Add => value.wrapping_add(operand),
            Self::Multiply => value.wrapping_mul(operand),
            Self::Divide => value.checked_div(operand).unwrap_or(value),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: u32 = 0x0800_0000;

    struct Memory {
        bytes: Vec<u8>,
        keys: u32,
        touch: Option<(u32, u32)>,
        random: u32,
    }

    impl Memory {
        fn at(&mut self, address: u32, size: usize) -> Option<&mut [u8]> {
            let start = address.checked_sub(BASE)? as usize;
            self.bytes.get_mut(start..start + size)
        }

        fn word(&mut self, offset: u32) -> u32 {
            self.read32(BASE + offset).unwrap()
        }
    }

    impl World for Memory {
        fn read8(&mut self, address: u32) -> Option<u8> {
            self.at(address, 1).map(|bytes| bytes[0])
        }
        fn read16(&mut self, address: u32) -> Option<u16> {
            self.at(address, 2).map(|bytes| u16::from_le_bytes([bytes[0], bytes[1]]))
        }
        fn read32(&mut self, address: u32) -> Option<u32> {
            self.at(address, 4).map(|bytes| u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
        }
        fn write8(&mut self, address: u32, value: u8) -> bool {
            self.write_bytes(address, &[value])
        }
        fn write16(&mut self, address: u32, value: u16) -> bool {
            self.write_bytes(address, &value.to_le_bytes())
        }
        fn write32(&mut self, address: u32, value: u32) -> bool {
            self.write_bytes(address, &value.to_le_bytes())
        }
        fn write_bytes(&mut self, address: u32, bytes: &[u8]) -> bool {
            self.at(address, bytes.len()).map(|target| target.copy_from_slice(bytes)).is_some()
        }
        fn copy(&mut self, from: u32, to: u32, size: u32) -> bool {
            let Some(bytes) = self.at(from, size as usize).map(|bytes| bytes.to_vec()) else { return false };
            self.write_bytes(to, &bytes)
        }
        fn find(&mut self, start: u32, size: u32, pattern: &[u8]) -> Option<u32> {
            let area = self.at(start, size as usize)?;
            area.windows(pattern.len()).position(|bytes| bytes == pattern).map(|at| start + at as u32)
        }
        fn are_keys_down(&mut self, keys: u32) -> bool {
            self.keys & keys == keys
        }
        fn touch(&mut self) -> Option<(u32, u32)> {
            self.touch
        }
        fn random(&mut self) -> u32 {
            self.random
        }
        fn run_native(&mut self, code: &[u32], registers: &mut Registers) {
            registers.data[0] = code.iter().sum();
        }
    }

    fn memory() -> Memory {
        let mut memory = Memory { bytes: vec![0; 0x1000], keys: 0, touch: None, random: 0 };
        for index in 0..16 {
            memory.write32(BASE + 0x100 + index * 4, 0x10 * (index + 1));
        }
        memory
    }

    fn lines(text: &str) -> Vec<Line> {
        let words: Vec<u32> =
            text.split_whitespace().map(|word| u32::from_str_radix(word, 16).unwrap()).collect();
        words.as_chunks().0.to_vec()
    }

    fn run_on(memory: &mut Memory, text: &str) -> Result<(), Stop> {
        run(&lines(text), &mut [0; 2], memory)
    }

    fn result(text: &str) -> u32 {
        let mut memory = memory();
        assert_eq!(run_on(&mut memory, text), Ok(()), "{text}");
        memory.word(0)
    }

    #[test]
    fn values_of_each_size_are_written() {
        assert_eq!(result("08000000 12345678"), 0x1234_5678);
        assert_eq!(result("18000002 0000ABCD 28000000 000000EF"), 0xABCD_00EF);
        assert_eq!(result("D3000000 08000000 00000000 00000007"), 7, "オフセットを足す");
        assert_eq!(result("D3000000 08000100 DC000000 FFFFFF00 00000000 00000007"), 7);
    }

    #[test]
    fn conditions_compare_the_written_value_with_memory() {
        let passes =
            |condition: &str| result(&format!("{condition} 08000000 00000001 D0000000 00000000")) == 1;
        let cases = [
            ("38000100 00000011", true),
            ("38000100 00000010", false),
            ("48000100 0000000F", true),
            ("48000100 00000010", false),
            ("58000100 00000010", true),
            ("58000100 00000011", false),
            ("68000100 00000011", true),
            ("68000100 00000010", false),
            ("78000100 00000011", true),
            ("88000100 0000000F", true),
            ("98000100 00000010", true),
            ("A8000100 00000010", false),
            ("98000100 FFEF0010", true),
            ("98000100 00100000", true),
        ];
        for (condition, expected) in cases {
            assert_eq!(passes(condition), expected, "{condition}");
        }
    }

    #[test]
    fn other_values_can_be_compared() {
        let passes = |setup: &str, condition: &str| {
            result(&format!("{setup} {condition} D3000000 08000000 00000000 00000001 D0000000 00000000")) == 1
        };
        assert!(passes("D5000000 00000011 DFFFFFFF 00000001", "38000100 00000000"), "メモリーとデータ");
        assert!(!passes("D5000000 00000010 DFFFFFFF 00000001", "38000100 00000000"));
        assert!(passes("D5000000 00000005 DFFFFFFF 00000002", "50000000 00000005"), "データと数");
        assert!(passes("DFFFFFFF 00000003", "50000000 00000000"), "記憶と数");
        assert!(passes("D5000000 00000009 DFFFFFFF 00000004", "40000000 00000000"), "データと記憶");
        let minus_one = "D5000000 BF800000 DFFFFFFE 00000001 DFFFFFFF 00000002";
        assert!(passes(minus_one, "30000000 00000000"), "小数として、0 は -1 より大きい");
    }

    #[test]
    fn conditions_nest() {
        let both = |outer: &str, inner: &str| {
            result(&format!("58000100 {outer} 58000104 {inner} 08000000 00000002 D2000000 00000000"))
        };
        assert_eq!(both("00000010", "00000020"), 2);
        assert_eq!(both("00000011", "00000020"), 0);
        assert_eq!(both("00000010", "00000021"), 0);
        let after_inner = "58000100 00000010 58000104 00000000 08000000 00000009 D0000000 00000000 \
                           08000000 00000003";
        assert_eq!(result(after_inner), 3);
        let skipped = "58000100 00000000 58000104 00000020 D0000000 00000000 08000000 00000003";
        assert_eq!(result(skipped), 0, "外側が外れていれば、内側が終わっても飛ばし続ける");
    }

    #[test]
    fn a_full_end_starts_over() {
        let code = "D3000000 08000100 50000000 00000000 D2000000 00000000 08000000 00000005";
        assert_eq!(result(code), 5, "オフセットが 0 に戻る");
        assert_eq!(result("D2000000 00000001 08000000 00000005"), 0, "ここで終わる");
        let conditional = "58000100 00000000 D2000000 00000001 D0000000 00000000 08000000 00000005";
        assert_eq!(result(conditional), 5);
    }

    #[test]
    fn loops_repeat_the_given_number_of_times() {
        let count =
            |start: &str, end: &str| result(&format!("{start} D3000000 08000000 F1000000 00000001 {end}"));
        assert_eq!(count("C0000000 00000005", "D1000000 00000000"), 5);
        assert_eq!(count("C0000000 00000005", "D0000000 00000000"), 5, "条件の終わりでも繰り返す");
        assert_eq!(count("C0000000 00000005", "D2000000 00000000"), 5);
        assert_eq!(count("C0000000 00000000", "D1000000 00000000"), 0);
        assert_eq!(count("D5000001 00000003 C1000000 00000000", "D1000000 00000000"), 3);
        assert_eq!(count("D5000002 00000004 C2000000 00000000", "D1000000 00000000"), 4);
        let twice = "C0000000 00000003 C0000000 00000004";
        assert_eq!(count(twice, "D1000000 00000000 D1000000 00000000"), 12);
        assert_eq!(count(twice, "D2000000 00000000"), 12, "まとめて終える");
    }

    #[test]
    fn loops_can_be_left_early() {
        let code = "D3000000 08000100 C0000000 00000010 \
                    50000000 00000030 D0000000 00000001 D0000000 00000000 \
                    DC000000 00000004 D1000000 00000000 \
                    DF000000 00020000 D3000000 08000000 D6000000 00000000";
        assert_eq!(result(code), 0x0800_0108);
    }

    #[test]
    fn data_moves_between_memory_and_registers() {
        assert_eq!(result("D9000000 08000100 D4000000 00000001 D6000000 08000000"), 0x11);
        assert_eq!(result("DA000000 08000100 D7000000 08000000 D7000000 08000000"), 0x0010_0010);
        assert_eq!(result("D5000000 000001FF D8000000 08000000 D8000000 08000000"), 0xFFFF);
        assert_eq!(result("DB000000 08000104 D6000000 08000000"), 0x20);
        assert_eq!(result("D5000001 00000001 D5000002 00000002 D4000002 00000004 D6000002 08000000"), 7);
        assert_eq!(result("D5000001 00000001 D5000002 00000002 D4000001 00000004 D6000001 08000000"), 7);
        assert_eq!(result("B8000200 00000000 08000000 00000001"), 1, "0 を読んだら、オフセットは 0");
    }

    #[test]
    fn registers_can_be_switched_and_copied() {
        assert_eq!(result("D3000001 08000000 DF000000 00000001 00000000 00000004"), 4);
        assert_eq!(result("DF000001 00000001 D5000000 00000006 D6000002 08000000"), 6);
        assert_eq!(result("D5000001 00000008 DF000001 00010000 D6000002 08000000"), 8);
        assert_eq!(result("D5000002 00000008 DF000001 00010001 D6000001 08000000"), 8);
        assert_eq!(result("D3000000 08000000 DF000000 00010000 DF000000 00000001 00000000 00000003"), 3);
        assert_eq!(result("D3000000 08000000 DF000000 00020000 D3000000 00000000 D6000001 08000000"), BASE);
        assert_eq!(result("D5000001 08000000 DF000001 00020000 00000000 00000002"), 2);
        let stored =
            "D5000001 0000000A DF000002 00020000 D5000001 00000000 DF000002 00010000 D6000001 08000000";
        assert_eq!(result(stored), 0xA);
    }

    #[test]
    fn storage_survives_until_the_next_run() {
        let mut memory = memory();
        let mut storage = [0; 2];
        let code = lines("DF000002 00010000 D4000000 00000001 DF000002 00020000 D6000000 08000000");
        for expected in 1..=3 {
            run(&code, &mut storage, &mut memory).unwrap();
            assert_eq!((memory.word(0), storage[0]), (expected, expected));
        }
    }

    #[test]
    fn arithmetic_works_on_data_and_memory() {
        let on_data =
            |start: &str, operation: &str| result(&format!("D5000000 {start} {operation} D6000000 08000000"));
        assert_eq!(on_data("00000006", "F4000000 00000007"), 42);
        assert_eq!(on_data("0000002A", "F5000000 00000005"), 8);
        assert_eq!(on_data("0000002A", "F5000000 00000000"), 42, "0 では割らない");
        assert_eq!(on_data("0000000C", "F6000000 0000000A"), 8);
        assert_eq!(on_data("0000000C", "F7000000 0000000A"), 14);
        assert_eq!(on_data("0000000C", "F8000000 0000000A"), 6);
        assert_eq!(on_data("0000000C", "F9000000 00000000"), !0xC);
        assert_eq!(on_data("0000000C", "FA000000 00000004"), 0xC0);
        assert_eq!(on_data("0000000C", "FB000000 00000002"), 3);
        assert_eq!(on_data("0000000C", "FA000000 00000020"), 0);

        let memory = |operation: &str| result(&format!("08000000 0000000A D3000000 08000000 {operation}"));
        assert_eq!(memory("F1000000 00000005"), 15);
        assert_eq!(memory("F2000000 00000005"), 50);
        assert_eq!(memory("F3000000 00000003"), 3);
    }

    #[test]
    fn fractions_are_calculated_when_asked() {
        let bits = |value: f32| format!("{:08X}", value.to_bits());
        let float = "DFFFFFFE 00000001";
        let code = format!(
            "{float} D5000000 {} F4000000 {} D4000000 {} F5000000 {} D6000000 08000000",
            bits(1.5),
            bits(2.0),
            bits(1.0),
            bits(-8.0)
        );
        assert_eq!(f32::from_bits(result(&code)), -0.5);
        assert_eq!(result("D5000000 00000003 DFFFFFFE 00000011 D6000000 08000000"), 3.0_f32.to_bits());
        let back = format!("D5000000 {} {float} DFFFFFFE 00000010 D6000000 08000000", bits(-3.7));
        assert_eq!(result(&back) as i32, -3);
        let memory = format!(
            "08000000 {} D3000000 08000000 F0000001 00000001 F2000000 {} F0000001 00000000 F1000000 00000001",
            bits(2.5),
            bits(4.0)
        );
        assert_eq!(result(&memory), 10.0_f32.to_bits() + 1);
    }

    #[test]
    fn blocks_of_bytes_are_written_copied_and_found() {
        assert_eq!(result("E8000000 00000004 12345678 00000000"), 0x1234_5678);
        assert_eq!(result("08000000 FFFFFFFF E8000000 00000003 12345678 00000000"), 0xFF34_5678);
        let two_lines =
            "E8000000 0000000C 00000001 00000002 00000003 99999999 D9000000 08000008 D6000000 08000000";
        assert_eq!(result(two_lines), 3);
        let skipped = "58000100 00000000 E8000004 0000000C D2000000 00000000 00000003 00000000 08000000 00000001 D0000000 00000000";
        assert_eq!(result(skipped), 0);
        assert_eq!(result("D3000000 08000000 D3000001 08000104 FC000000 00000004"), 0x20);

        let find = |pattern: &str| {
            result(&format!(
                "D3000000 08000000 FE000004 00000200 {pattern} 00000000 DF000000 00020000 \
                             D3000000 08000000 D6000000 00000000 D0000000 00000000"
            ))
        };
        assert_eq!(find("00000030"), 0x0800_0108);
        assert_eq!(find("12121212"), 0);
    }

    #[test]
    fn buttons_and_touch_are_conditions() {
        let mut memory = memory();
        memory.keys = 0x201;
        memory.touch = Some((100, 50));
        let mut passes = |condition: &str| {
            let code = format!("08000000 00000000 {condition} 08000000 00000001 D0000000 00000000");
            run_on(&mut memory, &code).unwrap();
            memory.word(0) == 1
        };
        assert!(passes("DD000000 00000201") && passes("DD000000 00000200"));
        assert!(!passes("DD000000 00000203"));
        assert!(passes("DE000000 00640064") && passes("DE000001 00F00032"));
        assert!(!passes("DE000000 00630000") && !passes("DE000001 00F00033"));
        memory.touch = None;
        let code = "DE000000 FFFF0000 08000000 00000009 D0000000 00000000";
        run_on(&mut memory, code).unwrap();
        assert_ne!(memory.word(0), 9, "触れていなければ、どこにも当てはまらない");
    }

    #[test]
    fn random_numbers_stay_in_the_range() {
        let mut memory = memory();
        for (random, expected) in [(0, 5), (4, 9), (5, 5), (u32::MAX, 5)] {
            memory.random = random;
            run_on(&mut memory, "FF000005 00000009 D6000000 08000000").unwrap();
            assert_eq!(memory.word(0), expected);
        }
    }

    #[test]
    fn embedded_instructions_get_the_registers() {
        assert_eq!(result("F0F00000 0000000C 00000001 00000002 00000003 00000000 D6000000 08000000"), 6);
        assert_eq!(
            result(
                "58000100 00000000 F0F00000 00000008 D0000000 00000000 D0000000 00000000 08000000 00000001"
            ),
            1
        );
    }

    #[test]
    fn mistakes_stop_the_code() {
        let stop = |text: &str| run_on(&mut memory(), text).unwrap_err();
        assert_eq!(stop("01000000 00000001"), Stop::BadAddress(0x0100_0000));
        assert_eq!(stop("B1000000 00000000"), Stop::BadAddress(0x0100_0000));
        assert_eq!(stop("08000FFE 00000001"), Stop::BadAddress(0x0800_0FFE));
        assert_eq!(stop("E8000000 00000009 00000000 00000000"), Stop::Truncated);
        assert_eq!(stop("F0F00000 00000009 00000000 00000000"), Stop::Truncated);
        assert_eq!(stop("D5000003 00000000"), Stop::Unknown([0xD500_0003, 0]));
        assert_eq!(stop("FD000000 00000000"), Stop::Unknown([0xFD00_0000, 0]));
        assert_eq!(stop("DF000003 00000000"), Stop::Unknown([0xDF00_0003, 0]));
        assert_eq!(stop("C0000000 FFFFFFFF D1000000 00000000"), Stop::TooLong);
    }
}
