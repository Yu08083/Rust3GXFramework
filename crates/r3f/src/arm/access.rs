use super::Registers;
use super::relocate::{field, is_branch_exchange, is_data_processing, is_immediate_offset, opcode};
use super::step::shifted;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Access {
    pub reads: bool,
    pub writes: bool,
    pub address: Option<u32>,
    pub size: u32,
}

pub(crate) fn access(word: u32, registers: &Registers, lost: u16) -> Option<Access> {
    if word >> 28 == 0xF {
        return None;
    }
    let bit = |index: u32| word >> index & 1 != 0;
    let (is_load, writes_back, is_added, is_offset_first) = (bit(20), bit(21), bit(23), bit(24));
    let lost = lost | loaded(word);
    let known = |register: u32| (lost >> register & 1 == 0).then(|| registers.operand(register));
    let base = known(field(word, 16));
    let simple = |address, size| Access { reads: is_load, writes: !is_load, address, size };
    let single = |offset: Option<u32>| match (is_offset_first, writes_back) {
        (true, true) => base,
        (is_offset_first, _) if is_offset_first == is_added => Some(base?.wrapping_add(offset?)),
        _ => Some(base?.wrapping_sub(offset?)),
    };
    let byte_or_word = if bit(22) { 1 } else { 4 };

    Some(match word >> 25 & 7 {
        0b000 if word & 0x90 == 0x90 => match (word >> 5 & 3, is_load) {
            (0, _) if word >> 23 & 3 == 0b11 => simple(base, [4, 8, 1, 2][(word >> 21 & 3) as usize]),
            (0, _) if bit(24) => Access { reads: true, writes: true, address: base, size: byte_or_word },
            (0, _) => return None,
            (kind, _) => {
                let (reads, size) = match (kind, is_load) {
                    (0b10, true) => (true, 1),
                    (0b10 | 0b11, false) => (kind == 0b10, 8),
                    _ => (is_load, 2),
                };
                let immediate = word >> 4 & 0xF0 | word & 0xF;
                let offset = if is_immediate_offset(word) { Some(immediate) } else { known(field(word, 0)) };
                Access { reads, writes: !reads, address: single(offset), size }
            }
        },
        0b010 => simple(single(Some(word & 0xFFF)), byte_or_word),
        0b011 if !bit(4) => {
            simple(single(known(field(word, 0)).map(|_| shifted(word, registers))), byte_or_word)
        }
        0b100 => {
            let size = (word & 0xFFFF).count_ones() * 4;
            let lowest = base.map(|base| match (is_added, writes_back) {
                (true, true) => base.wrapping_sub(size),
                (false, false) => base.wrapping_sub(size),
                _ => base,
            });
            let shift = if is_offset_first == is_added { 4 } else { 0 };
            simple(lowest.map(|lowest| lowest.wrapping_add(shift)), size)
        }
        0b110 if matches!(word >> 8 & 0xF, 10 | 11) && word & 0x0FA0_0000 != 0x0C00_0000 => {
            let distance = (word & 0xFF) * 4;
            match (is_offset_first && !writes_back, is_added) {
                (true, _) => simple(single(Some(distance)), if bit(8) { 8 } else { 4 }),
                (false, true) if writes_back => {
                    simple(base.map(|base| base.wrapping_sub(distance)), distance)
                }
                _ => simple(base, distance),
            }
        }
        _ => return None,
    })
}

impl Access {
    pub fn contains(self, address: u32) -> bool {
        self.address.is_some_and(|start| address.wrapping_sub(start) < self.size)
    }
}

fn loaded(word: u32) -> u16 {
    let data = 1 << field(word, 12);
    let is_load = word >> 20 & 1 != 0;
    match word >> 25 & 7 {
        0b000 if word & 0x90 != 0x90 => 0,
        0b000 if word >> 5 & 3 == 0b10 && !is_load || word & 0x0FF0_0FF0 == 0x01B0_0F90 => data | data << 1,
        0b000 if is_load || word & 0x0FB0_0FF0 == 0x0100_0090 => data,
        0b010 | 0b011 if is_load => data,
        0b100 if is_load => word as u16,
        _ => 0,
    }
}

pub(crate) fn written(word: u32) -> u16 {
    const LR: u16 = 1 << 14;
    let bit = |index: u32| word >> index & 1 != 0;
    let [base, data]: [u16; 2] = [16, 12].map(|at| 1 << field(word, at));
    let moved_base = if bit(21) || !bit(24) { base } else { 0 };
    let is_compare = opcode(word) & 0b1100 == 0b1000;
    match word >> 25 & 7 {
        0b101 if bit(24) || word >> 28 == 0xF => LR,
        0b101 => 0,
        _ if word >> 28 == 0xF => 0,
        0b000 if word & 0xF0 == 0x90 => base | data | data << 1,
        0b000 if word & 0x90 == 0x90 => loaded(word) | moved_base,
        0b000 if is_branch_exchange(word) => LR,
        0b000 if !is_data_processing(word) => base | data,
        0b000 | 0b001 if is_compare => 0,
        0b000 | 0b001 => data,
        0b011 if bit(4) => base | data,
        0b010 | 0b011 => loaded(word) | moved_base,
        0b100 => loaded(word) | if bit(21) { base } else { 0 },
        0b110 if word & 0x0FE0_0000 == 0x0C40_0000 => base | data,
        0b110 => moved_base,
        _ => data,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(word: u32, change: impl Fn(&mut Registers)) -> Option<Access> {
        let r = core::array::from_fn(|index| 0x1000 * index as u32);
        let mut registers =
            Registers { s: [0.0; 16], cpsr: 0, fpscr: 0, sp: 0xD000, r, lr: 0xE000, pc: 0x0010_0000 };
        change(&mut registers);
        access(word, &registers, 0)
    }

    fn read(address: u32, size: u32) -> Option<Access> {
        Some(Access { reads: true, writes: false, address: Some(address), size })
    }

    fn write(address: u32, size: u32) -> Option<Access> {
        Some(Access { reads: false, writes: true, address: Some(address), size })
    }

    #[test]
    fn common_forms_are_understood() {
        assert_eq!(run(0xE591_0010, |_| {}), read(0x1010, 4));
        assert_eq!(run(0xE551_0010, |_| {}), read(0x0FF0, 1));
        assert_eq!(run(0xE781_0102, |_| {}), write(0x1000 + 0x8000, 4));
        assert_eq!(run(0xE1C1_02B4, |_| {}), write(0x1024, 2));
        assert_eq!(run(0xE1C2_40D8, |_| {}), read(0x2008, 8));
        assert_eq!(run(0xED91_0A02, |_| {}), read(0x1008, 4));
        assert_eq!(run(0xE92D_4010, |_| {}), write(0xD000, 8));
        assert_eq!(run(0xE8BD_8010, |_| {}), read(0xD000 - 8, 8));
        assert_eq!(run(0xE59F_0010, |_| {}), read(0x0010_0018, 4));
    }

    #[test]
    fn a_changed_base_is_traced_back() {
        assert_eq!(run(0xE481_0004, |_| {}), write(0x1000 - 4, 4));
        assert_eq!(run(0xE5A1_0004, |_| {}), write(0x1000, 4));
        let lost = run(0xE591_1010, |_| {}).unwrap();
        assert_eq!((lost.reads, lost.address), (true, None));
        assert!(!lost.contains(0x1010));
        let registers = Registers { s: [0.0; 16], cpsr: 0, fpscr: 0, sp: 0, r: [0; 13], lr: 0, pc: 0 };
        let access = |lost| access(0xE781_0102, &registers, lost).unwrap().address;
        assert_eq!([access(1), access(1 << 1), access(1 << 2)], [Some(0), None, None]);
    }

    #[test]
    fn other_instructions_touch_nothing() {
        for word in [
            0xE081_0002,
            0xEB00_0010,
            0xE12F_FF1E,
            0xE001_0392,
            0xEE30_0A20,
            0xEC51_0B10,
            0xF5D1_F000,
            0xEF00_0032,
        ] {
            assert_eq!(run(word, |_| {}), None, "{word:08X}");
        }
    }

    #[test]
    #[ignore = "tests/instructions.py が使う"]
    fn check_a_file() {
        let path = std::env::var("R3F_CASES").expect("tests/instructions.py から実行してください");
        let mut unknown = 0;
        for line in std::fs::read_to_string(path).unwrap().lines() {
            let values: Vec<u32> =
                line.split(' ').map(|word| u32::from_str_radix(word, 16).unwrap()).collect();
            let [word, pc, cpsr, ..] = values[..] else { unreachable!() };
            let registers = |from: usize| Registers {
                s: [0.0; 16],
                cpsr,
                fpscr: 0,
                sp: values[from + 13],
                r: core::array::from_fn(|index| values[from + index]),
                lr: values[from + 14],
                pc,
            };
            let (before, after) = (registers(3), registers(18));
            let [next_pc, reads, writes, address, size] = values[33..] else { unreachable!() };
            let read = |address: u32| Some(address ^ 0x0800_0000);
            assert_eq!(super::super::next(word, &before, read), Some(next_pc), "{line}");
            let mut changed = (0..15).filter(|index| values[3 + index] != values[18 + index]);
            let missed = changed.find(|index| written(word) >> index & 1 == 0);
            assert!(missed.is_none(), "{missed:?}番のレジスターが変わった: {line}");
            match access(word, &after, 0) {
                None => assert_eq!((reads, writes), (0, 0), "{line}"),
                Some(found) => {
                    let is_done = super::super::passes(word, cpsr);
                    if is_done {
                        assert_eq!((found.reads as u32, found.writes as u32), (reads, writes), "{line}");
                        assert_eq!(found.size, size, "{line}");
                        assert_eq!(found.address.unwrap_or(address), address, "{line}");
                    }
                    unknown += found.address.is_none() as u32;
                }
            }
        }
        println!("わからない範囲 {unknown}");
    }
}
