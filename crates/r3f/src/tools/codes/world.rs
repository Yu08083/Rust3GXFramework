use alloc::boxed::Box;
use alloc::vec::Vec;
use core::ops::Range;

use super::machine::{Registers, World};
use crate::code::{self, RewriteError};
use crate::controller::{Controller, Key, Touch};
use crate::process::{MappedRange, Plain, code_range, read_mapped, write_mapped};
use crate::random;
use crate::sync::Local;

const SHARED_PAGE: Range<u32> = 0x01E8_1000..0x01E8_2000;

type Page = [u32; 1024];

static PAGE: Local<Option<Box<Page>>> = Local::new(None);

fn shared_page() -> u32 {
    PAGE.with(|page| page.get_or_insert_with(|| Box::new([0; 1024])).as_mut_ptr() as usize as u32)
}

pub struct Search {
    start: u32,
    size: u32,
    pattern: Vec<u8>,
    found: Option<u32>,
    retry_in: u32,
}

pub struct GameWorld<'a> {
    mapped: MappedRange,
    code: Range<u32>,
    searches: &'a mut Vec<Search>,
    pub rewrite_error: Option<RewriteError>,
}

impl<'a> GameWorld<'a> {
    pub fn new(searches: &'a mut Vec<Search>) -> Self {
        Self { mapped: MappedRange::default(), code: code_range(), searches, rewrite_error: None }
    }

    fn locate(&mut self, address: u32, size: usize) -> Option<u32> {
        let end = address.checked_add(size as u32)?;
        if SHARED_PAGE.start <= address && end <= SHARED_PAGE.end {
            return Some(address - SHARED_PAGE.start + shared_page());
        }
        self.mapped.contains(address, size).then_some(address)
    }

    fn read<T: Plain>(&mut self, address: u32) -> Option<T> {
        let address = self.locate(address, size_of::<T>())?;
        Some(unsafe { read_mapped(address) })
    }

    fn write<T: Plain>(&mut self, address: u32, value: T, bytes: &[u8]) -> bool {
        if self.code.contains(&address) {
            return self.patch(address, bytes);
        }
        let Some(address) = self.locate(address, size_of::<T>()) else { return false };
        unsafe { write_mapped(address, value) };
        true
    }

    fn patch(&mut self, address: u32, bytes: &[u8]) -> bool {
        let start = address & !3;
        let end = (address + bytes.len() as u32).next_multiple_of(4);
        let words = (start..end).step_by(4).map(|word| self.read::<u32>(word));
        let Some(mut words) = words.collect::<Option<Vec<u32>>>() else { return false };
        for (at, byte) in (address - start..).zip(bytes) {
            let shift = at % 4 * 8;
            let word = &mut words[at as usize / 4];
            *word = *word & !(0xFF << shift) | u32::from(*byte) << shift;
        }
        match code::patch(start, &words) {
            Ok(()) => true,
            Err(error) => {
                self.rewrite_error = Some(error);
                false
            }
        }
    }

    fn scan(&mut self, start: u32, size: u32, pattern: &[u8]) -> Option<u32> {
        const PAGE: u32 = 0x1000;
        let end = start.saturating_add(size);
        let mut at = start;
        while at < end {
            let mut stop = at;
            while stop < end && self.mapped.contains(stop, 1) {
                stop = (stop & !(PAGE - 1)).saturating_add(PAGE).min(end);
            }
            if stop > at {
                let bytes =
                    unsafe { core::slice::from_raw_parts(at as usize as *const u8, (stop - at) as usize) };
                if let Some(found) = bytes.windows(pattern.len()).position(|bytes| bytes == pattern) {
                    return Some(at + found as u32);
                }
            }
            at = (stop & !(PAGE - 1)).saturating_add(PAGE);
        }
        None
    }

    fn holds(&mut self, address: u32, bytes: &[u8]) -> bool {
        (address..).zip(bytes).all(|(address, byte)| self.read::<u8>(address) == Some(*byte))
    }
}

impl World for GameWorld<'_> {
    fn read8(&mut self, address: u32) -> Option<u8> {
        self.read(address)
    }

    fn read16(&mut self, address: u32) -> Option<u16> {
        self.read(address)
    }

    fn read32(&mut self, address: u32) -> Option<u32> {
        self.read(address)
    }

    fn write8(&mut self, address: u32, value: u8) -> bool {
        self.write(address, value, &[value])
    }

    fn write16(&mut self, address: u32, value: u16) -> bool {
        self.write(address, value, &value.to_le_bytes())
    }

    fn write32(&mut self, address: u32, value: u32) -> bool {
        self.write(address, value, &value.to_le_bytes())
    }

    fn write_bytes(&mut self, address: u32, bytes: &[u8]) -> bool {
        if bytes.is_empty() {
            return true;
        }
        if self.code.contains(&address) {
            return self.patch(address, bytes);
        }
        let Some(address) = self.locate(address, bytes.len()) else { return false };
        unsafe { (address as usize as *mut u8).copy_from(bytes.as_ptr(), bytes.len()) };
        true
    }

    fn copy(&mut self, from: u32, to: u32, size: u32) -> bool {
        let size = size as usize;
        let (Some(from), Some(to)) = (self.locate(from, size), self.locate(to, size)) else { return false };
        unsafe { (to as usize as *mut u8).copy_from(from as usize as *const u8, size) };
        true
    }

    fn find(&mut self, start: u32, size: u32, pattern: &[u8]) -> Option<u32> {
        const RETRY_INTERVAL: u32 = 60;
        if pattern.is_empty() {
            return None;
        }
        let is_same =
            |search: &Search| search.start == start && search.size == size && search.pattern == pattern;
        let index = self.searches.iter().position(is_same);
        if let Some(index) = index {
            if let Some(found) = self.searches[index].found
                && self.holds(found, pattern)
            {
                return Some(found);
            }
            let search = &mut self.searches[index];
            if search.found.is_none() && search.retry_in > 0 {
                search.retry_in -= 1;
                return None;
            }
            self.searches.swap_remove(index);
        }
        let found = self.scan(start, size, pattern);
        let search = Search { start, size, pattern: pattern.into(), found, retry_in: RETRY_INTERVAL };
        self.searches.push(search);
        found
    }

    fn are_keys_down(&mut self, keys: u32) -> bool {
        Controller::is_key_down(Key::from_bits(keys))
    }

    fn touch(&mut self) -> Option<(u32, u32)> {
        Touch::position()
    }

    fn random(&mut self) -> u32 {
        random::next()
    }

    fn run_native(&mut self, code: &[u32], registers: &mut Registers) {
        let Registers { offsets, data, storage } = registers;
        let ([offset1, offset2], [data1, data2], [storage1, storage2]) = (offsets, data, storage);
        let context = [
            offset1 as *mut u32,
            offset2,
            data1,
            data2,
            storage1,
            storage2,
            shared_page() as usize as *mut u32,
        ];
        unsafe { call_native(code.as_ptr(), &context) };
    }
}

#[cfg(target_arch = "arm")]
#[unsafe(naked)]
unsafe extern "C" fn call_native(code: *const u32, context: &[*mut u32; 7]) {
    core::arch::naked_asm!(
        "push   {{r3-r11, lr}}",
        "vpush  {{d8-d15}}",
        "vmrs   r2, fpscr",
        "push   {{r2, r3}}",
        "ldm    r1, {{r4-r10}}",
        "blx    r0",
        "pop    {{r2, r3}}",
        "vmsr   fpscr, r2",
        "vpop   {{d8-d15}}",
        "pop    {{r3-r11, pc}}",
    )
}

#[cfg(not(target_arch = "arm"))]
unsafe extern "C" fn call_native(_: *const u32, _: &[*mut u32; 7]) {
    unreachable!("ARM の命令は 3DS 上でしか使えません")
}
