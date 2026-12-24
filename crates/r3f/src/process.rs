use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::ops::Range;

use crate::code::{self, RewriteError};
use crate::pause::pause;
use crate::running;
use crate::sys::svc::{self, ProcessInfo};

pub struct Process;

macro_rules! accessors {
    ($($read:ident $write:ident $kind:ty)*) => { $(
        pub fn $read(address: u32) -> Option<$kind> {
            read(address)
        }

        pub fn $write(address: u32, value: $kind) -> bool {
            write(address, value)
        }
    )* };
}

impl Process {
    accessors! {
        read8 write8 u8
        read16 write16 u16
        read32 write32 u32
        read64 write64 u64
        read_float write_float f32
    }

    pub fn follow(address: u32, offsets: &[u32]) -> Option<u32> {
        offsets.iter().try_fold(address, |address, offset| Self::read32(address)?.checked_add(*offset))
    }

    pub fn read_bytes(address: u32, size: usize) -> Option<Vec<u8>> {
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(size).ok()?;
        bytes.extend_from_slice(slice(address, size)?);
        Some(bytes)
    }

    pub fn write_bytes(address: u32, bytes: &[u8]) -> bool {
        let is_mapped = is_mapped(address, bytes.len());
        if is_mapped {
            unsafe { (address as usize as *mut u8).copy_from(bytes.as_ptr(), bytes.len()) };
        }
        is_mapped
    }

    pub fn copy(from: u32, to: u32, size: usize) -> bool {
        slice(from, size).is_some_and(|bytes| Self::write_bytes(to, bytes))
    }

    pub fn read_utf8(address: u32, size: usize) -> Option<String> {
        let bytes = slice(address, size)?;
        let end = bytes.iter().position(|byte| *byte == 0).unwrap_or(size);
        Some(String::from_utf8_lossy(&bytes[..end]).into_owned())
    }

    pub fn write_utf8(address: u32, size: usize, text: &str) -> bool {
        let end = (0..=size.min(text.len())).rev().find(|end| text.is_char_boundary(*end)).unwrap_or(0);
        let mut bytes = text.as_bytes()[..end].to_vec();
        bytes.resize(size, 0);
        Self::write_bytes(address, &bytes)
    }

    pub fn read_utf16(address: u32, length: usize) -> Option<String> {
        let (units, _) = slice(address, length * 2)?.as_chunks();
        let units = units.iter().map(|unit| u16::from_le_bytes(*unit));
        let text = char::decode_utf16(units.take_while(|unit| *unit != 0));
        Some(text.map(|character| character.unwrap_or(char::REPLACEMENT_CHARACTER)).collect())
    }

    pub fn write_utf16(address: u32, length: usize, text: &str) -> bool {
        let mut units: Vec<u16> = Vec::new();
        for character in text.chars() {
            if units.len() + character.len_utf16() > length {
                break;
            }
            units.extend_from_slice(character.encode_utf16(&mut [0; 2]));
        }
        units.resize(length, 0);
        let bytes: Vec<u8> = units.into_iter().flat_map(u16::to_le_bytes).collect();
        Self::write_bytes(address, &bytes)
    }

    pub fn is_mapped(address: u32, size: usize) -> bool {
        is_mapped(address, size)
    }

    pub fn patch(address: u32, instruction: u32) -> bool {
        running::record(patch(address, instruction))
    }

    pub fn restore(address: u32) -> bool {
        code::restore(|rewrite| rewrite.address == address)
    }

    pub fn find(pattern: &str) -> Option<u32> {
        let found = find(pattern);
        running::record(found);
        found.ok()
    }

    pub fn while_paused<R>(function: impl FnOnce() -> R) -> R {
        let _paused = pause();
        function()
    }

    pub fn title_id() -> u64 {
        svc::process_info(ProcessInfo::TitleId).unwrap_or(0)
    }
}

pub(crate) unsafe trait Plain: Copy + 'static {}

macro_rules! plain {
    ($($kind:ty)*) => { $(unsafe impl Plain for $kind {})* };
}
plain!(u8 u16 u32 u64 f32 [u32; 2]);

pub(crate) fn read<T: Plain>(address: u32) -> Option<T> {
    is_mapped(address, size_of::<T>()).then(|| unsafe { read_mapped(address) })
}

pub(crate) fn write<T: Plain>(address: u32, value: T) -> bool {
    let is_mapped = is_mapped(address, size_of::<T>());
    if is_mapped {
        unsafe { write_mapped(address, value) };
    }
    is_mapped
}

fn slice<'a>(address: u32, size: usize) -> Option<&'a [u8]> {
    is_mapped(address, size)
        .then(|| unsafe { core::slice::from_raw_parts(address as usize as *const u8, size) })
}

pub(crate) unsafe fn read_mapped<T: Plain>(address: u32) -> T {
    let pointer = address as usize as *const T;
    unsafe { if pointer.is_aligned() { pointer.read_volatile() } else { pointer.read_unaligned() } }
}

pub(crate) unsafe fn write_mapped<T: Plain>(address: u32, value: T) {
    let pointer = address as usize as *mut T;
    unsafe {
        if pointer.is_aligned() { pointer.write_volatile(value) } else { pointer.write_unaligned(value) }
    }
}

pub(crate) fn is_mapped(address: u32, size: usize) -> bool {
    MappedRange::default().contains(address, size)
}

const USER_END: u32 = 0x4000_0000;

fn region_at(address: u32) -> Option<svc::MemoryRegion> {
    const RESERVED: u32 = 1;
    svc::query_memory(address).ok().filter(|region| region.state > RESERVED && address < USER_END)
}

#[derive(Default)]
pub(crate) struct MappedRange {
    start: u32,
    end: u32,
}

impl MappedRange {
    pub fn contains(&mut self, address: u32, size: usize) -> bool {
        let end = address.saturating_add(size as u32);
        while address < self.start || self.end < end {
            let is_inside = (self.start..self.end).contains(&address);
            let next = if is_inside { self.end } else { address };
            let Some(region) = region_at(next) else { return false };
            if !is_inside {
                self.start = region.address;
            }
            self.end = region.address.saturating_add(region.size);
        }
        true
    }
}

fn patch(address: u32, instruction: u32) -> Result<(), RewriteError> {
    code::patch(address, &[instruction])
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum FindError {
    Invalid,
    NotFound,
    Ambiguous(u32, u32),
}

impl fmt::Display for FindError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid => f.write_str("命令の並びは、8桁の16進数（または ?）を空白で区切って書きます"),
            Self::NotFound => f.write_str("命令の並びが見つかりません"),
            Self::Ambiguous(first, second) => {
                write!(f, "命令の並びが2か所以上に一致しました（{first:08X}, {second:08X}）")
            }
        }
    }
}

pub(crate) fn game_code() -> Option<(u32, &'static [u32])> {
    let info = |kind| svc::process_info(kind).unwrap_or(0) as u32;
    let (start, size) = (info(ProcessInfo::CodeAddress), info(ProcessInfo::CodeSize) as usize);
    if size == 0 || !is_mapped(start, size) {
        return None;
    }
    Some((start, unsafe { core::slice::from_raw_parts(start as usize as *const u32, size / 4) }))
}

pub(crate) fn code_range() -> Range<u32> {
    let info = |kind| svc::process_info(kind).unwrap_or(0) as u32;
    let start = info(ProcessInfo::CodeAddress);
    start..start + info(ProcessInfo::CodeSize)
}

fn find(pattern: &str) -> Result<u32, FindError> {
    let pattern = parse(pattern).ok_or(FindError::Invalid)?;
    let (start, code) = game_code().ok_or(FindError::NotFound)?;
    let mut found = matches(&pattern, code).map(|index| start + index as u32 * 4);
    let first = found.next().ok_or(FindError::NotFound)?;
    found.next().map_or(Ok(first), |second| Err(FindError::Ambiguous(first, second)))
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Masked {
    pub value: u32,
    pub mask: u32,
}

fn parse(pattern: &str) -> Option<Vec<Masked>> {
    let word = |text: &str| {
        if text.len() != 8 {
            return None;
        }
        text.chars().try_fold(Masked { value: 0, mask: 0 }, |word, character| {
            let (value, mask) = if character == '?' { (0, 0) } else { (character.to_digit(16)?, 0xF) };
            Some(Masked { value: word.value << 4 | value, mask: word.mask << 4 | mask })
        })
    };
    let words: Vec<Masked> = pattern.split_whitespace().map(word).collect::<Option<_>>()?;
    words.iter().any(|word| word.mask != 0).then_some(words)
}

fn matches(pattern: &[Masked], code: &[u32]) -> impl Iterator<Item = usize> {
    code.windows(pattern.len()).enumerate().filter_map(|(index, words)| {
        let is_match = pattern.iter().zip(words).all(|(wanted, word)| word & wanted.mask == wanted.value);
        is_match.then_some(index)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn positions(pattern: &str, code: &[u32]) -> Vec<usize> {
        matches(&parse(pattern).unwrap(), code).collect()
    }

    #[test]
    fn question_marks_match_any_digit() {
        let code = [0, 0xE59F_1234, 0xE12F_FF1E, 0xE59F_2034, 0xE12F_FF1E, 0xE59F_30FF];
        assert_eq!(positions("E59F?0?? E12FFF1E", &code), [3]);
    }

    #[test]
    fn matches_at_both_ends_and_overlapping_ones_are_found() {
        assert_eq!(positions("0000000a ????????", &[0xA, 1, 0xA, 2]), [0, 2]);
        assert_eq!(positions("0000000A ????????", &[0xA, 1, 0xA]), [0]);
        assert_eq!(positions("00000001 00000001", &[1, 1, 1]), [0, 1]);
        assert_eq!(positions("00000001 00000001", &[1]), []);
    }

    #[test]
    fn wrong_patterns_are_rejected() {
        for pattern in ["", "????????", "E59F", "E59F1234E12FFF1E", "E59F123G", "あいう"] {
            assert_eq!(parse(pattern), None, "{pattern}");
        }
    }
}
