mod access;
mod disassemble;
mod registers;
mod relocate;
mod step;

pub(crate) use access::{Access, access, written};
pub(crate) use disassemble::disassemble;
pub use registers::Registers;
pub(crate) use relocate::{JUMP_TO_NEXT_WORD, RelocateError, leaves_function, relocate, writes_pc};
pub(crate) use step::{next, passes};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Target {
    Jump(u32),
    Call(u32),
    Data(u32),
    Address(u32),
}

impl Target {
    pub fn address(self) -> u32 {
        let (Self::Jump(address) | Self::Call(address) | Self::Data(address) | Self::Address(address)) = self;
        address
    }

    pub fn of(word: u32, address: u32) -> Option<Self> {
        const PC: u32 = 15;
        let pc = address.wrapping_add(8);
        let is_based_on_pc = word >> 16 & 0xF == PC;
        let offset = |distance: u32| {
            let adds = word >> 23 & 1 != 0;
            if adds { pc.wrapping_add(distance) } else { pc.wrapping_sub(distance) }
        };
        let branch = pc.wrapping_add(((word << 8) as i32 >> 6) as u32);
        let is_unconditional_space = word >> 28 == 0xF;
        match word >> 25 & 7 {
            0b101 if is_unconditional_space => Some(Self::Call(branch + (word >> 23 & 2) + 1)),
            _ if is_unconditional_space => None,
            0b101 if word >> 24 & 1 != 0 => Some(Self::Call(branch)),
            0b101 => Some(Self::Jump(branch)),
            0b010 if is_based_on_pc && word >> 24 & 1 != 0 => Some(Self::Data(offset(word & 0xFFF))),
            0b110 if is_based_on_pc && word & 0x0120_0E00 == 0x0100_0A00 => {
                Some(Self::Data(offset((word & 0xFF) * 4)))
            }
            0b001 if is_based_on_pc => {
                let value = (word & 0xFF).rotate_right((word >> 8 & 0xF) * 2);
                match word >> 21 & 0xF {
                    0b0100 => Some(Self::Address(pc.wrapping_add(value))),
                    0b0010 => Some(Self::Address(pc.wrapping_sub(value))),
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

pub(crate) fn is_in_exclusive_access(code: &[u32]) -> bool {
    const LONGEST: usize = 16;
    let kinds = code.iter().rev().take(LONGEST).filter_map(|word| match word & 0x0F90_0FF0 {
        0x0190_0F90 => Some(true),
        0x0180_0F90 => Some(false),
        _ => None,
    });
    kinds.take(1).any(|is_load| is_load)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exclusive_access_is_recognized() {
        const LDREX: u32 = 0xE190_0F9F;
        const ADD: u32 = 0xE280_0001;
        const STREX: u32 = 0xE181_2F90;
        assert!(is_in_exclusive_access(&[LDREX]) && is_in_exclusive_access(&[LDREX, ADD]));
        assert!(!is_in_exclusive_access(&[LDREX, ADD, STREX]) && !is_in_exclusive_access(&[ADD]));
        assert!(!is_in_exclusive_access(&[]));
    }

    #[test]
    fn targets_are_found_in_every_form() {
        const ADDRESS: u32 = 0x0010_0000;
        let target = |word| Target::of(word, ADDRESS);
        assert_eq!(target(0xEA00_0040), Some(Target::Jump(ADDRESS + 0x108)));
        assert_eq!(target(0x1AFF_FFFE), Some(Target::Jump(ADDRESS)));
        assert_eq!(target(0xEBFF_FFC0), Some(Target::Call(ADDRESS + 8 - 0x100)));
        assert_eq!(target(0xFB00_0000), Some(Target::Call(ADDRESS + 0xB)), "blx（Thumb）");
        assert_eq!(target(0xE59F_0010), Some(Target::Data(ADDRESS + 0x18)));
        assert_eq!(target(0xE51F_F004), Some(Target::Data(ADDRESS + 4)));
        assert_eq!(target(0xED1F_0B02), Some(Target::Data(ADDRESS)), "vldr");
        assert_eq!(target(0xE28F_0C01), Some(Target::Address(ADDRESS + 0x108)));
        assert_eq!(target(0xE24F_1008), Some(Target::Address(ADDRESS)));
        for word in [0xE590_0010, 0xE12F_FF1E, 0xE3A0_0001, 0xF5DF_F010, 0xE280_0004] {
            assert_eq!(target(word), None, "{word:08X}");
        }
    }
}
