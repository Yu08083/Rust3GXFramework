use alloc::vec::Vec;

use crate::arm::Registers;
use crate::sys::svc;

pub const STACK_WORDS: usize = 24;
const RECENT: usize = 32;
const ORIGINS: usize = 32;

#[derive(Clone, Copy)]
pub struct Snapshot {
    pub number: u32,
    pub origin: u32,
    pub registers: Registers,
    pub stack: [u32; STACK_WORDS],
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Origin {
    pub address: u32,
    pub count: u32,
    pub is_certain: bool,
    key: u32,
}

pub struct Record {
    pub hits: u32,
    origins: Vec<Origin>,
    pub others: u32,
    recent: Vec<Snapshot>,
}

impl Record {
    pub fn new() -> Self {
        Self { hits: 0, origins: Vec::with_capacity(ORIGINS), others: 0, recent: Vec::with_capacity(RECENT) }
    }

    pub fn clear(&mut self) {
        (self.hits, self.others) = (0, 0);
        self.origins.clear();
        self.recent.clear();
    }

    pub fn add(&mut self, key: u32, registers: &Registers, locate: impl FnOnce() -> (u32, bool)) {
        self.hits = self.hits.wrapping_add(1);
        let origin = match self.origins.iter().position(|known| known.key == key) {
            Some(index) => {
                self.origins[index].count += 1;
                self.origins[index].address
            }
            None => {
                let (address, is_certain) = locate();
                if self.origins.len() < ORIGINS {
                    self.origins.push(Origin { address, count: 1, is_certain, key });
                } else {
                    self.others += 1;
                }
                address
            }
        };
        let stack = read_stack(registers.sp);
        let snapshot = Snapshot { number: self.hits, origin, registers: *registers, stack };
        if self.recent.len() < RECENT {
            self.recent.push(snapshot);
        } else {
            self.recent[(self.hits as usize - 1) % RECENT] = snapshot;
        }
    }

    pub fn origins(&self) -> Vec<Origin> {
        let mut origins: Vec<Origin> = Vec::new();
        for origin in &self.origins {
            match origins.iter_mut().find(|other| other.address == origin.address) {
                Some(same) => {
                    same.count += origin.count;
                    same.is_certain |= origin.is_certain;
                }
                None => origins.push(*origin),
            }
        }
        origins.sort_by_key(|origin| core::cmp::Reverse(origin.count));
        origins
    }

    pub fn recent(&self) -> Vec<Snapshot> {
        let mut recent = self.recent.clone();
        recent.sort_by_key(|snapshot| core::cmp::Reverse(snapshot.number));
        recent
    }
}

fn read_stack(sp: u32) -> [u32; STACK_WORDS] {
    const PAGE: u32 = 0x1000;
    let mut stack = [0; STACK_WORDS];
    let available = (sp.next_multiple_of(PAGE) - sp) as usize / 4;
    for (index, word) in stack.iter_mut().take(available).enumerate() {
        *word = unsafe { (sp as usize as *const u32).add(index).read() };
    }
    stack
}

pub fn current_thread() -> u32 {
    svc::thread_local_storage() as usize as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registers(r0: u32) -> Registers {
        let mut r = [0; 13];
        r[0] = r0;
        Registers { s: [0.0; 16], cpsr: 0, fpscr: 0, sp: 0x1000, r, lr: 0, pc: 0 }
    }

    #[test]
    fn origins_are_counted_and_the_latest_hits_are_kept() {
        let mut record = Record::new();
        for number in 0..100 {
            let origin = [0x100, 0x200, 0x300, 0x300][number as usize % 4];
            record.add(number % 4, &registers(number), || (origin, number % 4 != 2));
        }
        assert_eq!(record.hits, 100);
        let origins: Vec<(u32, u32)> =
            record.origins().iter().map(|origin| (origin.address, origin.count)).collect();
        assert_eq!(origins, [(0x300, 50), (0x100, 25), (0x200, 25)]);
        assert!(record.origins()[0].is_certain, "1つでも確かなら、確かなものとする");
        let recent = record.recent();
        assert_eq!(recent.len(), RECENT);
        for (index, snapshot) in recent.iter().enumerate() {
            assert_eq!(snapshot.number, 100 - index as u32);
            assert_eq!(snapshot.registers.r[0], 99 - index as u32);
            assert_eq!(snapshot.origin, [0x100, 0x200, 0x300, 0x300][(99 - index) % 4]);
        }
    }

    #[test]
    fn too_many_origins_are_only_counted() {
        let mut record = Record::new();
        for address in 0..ORIGINS as u32 + 5 {
            record.add(address, &registers(0), || (address, true));
        }
        assert_eq!((record.origins().len(), record.others), (ORIGINS, 5));
        record.clear();
        assert_eq!((record.hits, record.others, record.origins().len(), record.recent().len()), (0, 0, 0, 0));
    }
}
