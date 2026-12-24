use alloc::vec::Vec;
use core::ops::Range;

use super::write_code;
use crate::arm::JUMP_TO_NEXT_WORD;
use crate::process::game_code;
use crate::sync::Local;

#[derive(Clone, Copy)]
struct Slot {
    address: u32,
    destination: u32,
}

const SLOT_WORDS: usize = 2;
const SLOT_SIZE: u32 = SLOT_WORDS as u32 * 4;

struct Slots {
    room: Option<Range<u32>>,
    used: Vec<Slot>,
}

static SLOTS: Local<Slots> = Local::new(Slots { room: None, used: Vec::new() });

pub(crate) fn jump(address: u32, destination: u32) -> Vec<u32> {
    match SLOTS.with(|slots| slots.reach(address, destination)) {
        Some(slot) => Vec::from([branch(address, slot)]),
        None => Vec::from([JUMP_TO_NEXT_WORD, destination]),
    }
}

pub(super) fn overlaps(address: u32, count: usize) -> bool {
    let end = address + count as u32 * 4;
    let is_inside = |slot: &Slot| slot.address < end && address < slot.address + SLOT_SIZE;
    SLOTS.with(|slots| slots.used.iter().any(is_inside))
}

impl Slots {
    fn reach(&mut self, address: u32, destination: u32) -> Option<u32> {
        const REACH: u32 = 31 << 20;
        let (start, code) = game_code()?;
        let room = self.room.get_or_insert_with(|| unused_end(code, start)).clone();
        if address.abs_diff(room.end) > REACH {
            return None;
        }
        let known = self.used.iter().find(|slot| slot.destination == destination);
        if let Some(slot) = known {
            return Some(slot.address);
        }

        let is_free = |address: &u32| {
            let index = (*address - start) as usize / 4;
            code.get(index..index + SLOT_WORDS).is_some_and(|words| words.iter().all(|word| *word == 0))
        };
        let next = room.step_by(SLOT_SIZE as usize).rev().find(is_free)?;
        write_code(next, &[JUMP_TO_NEXT_WORD, destination]);
        self.used.push(Slot { address: next, destination });
        Some(next)
    }
}

fn unused_end(code: &[u32], start: u32) -> Range<u32> {
    const MARGIN: usize = 8;
    let used = code.iter().rposition(|word| *word != 0).map_or(0, |last| last + 1);
    let free = (used + MARGIN).next_multiple_of(SLOT_WORDS).min(code.len());
    start + free as u32 * 4..start + code.len() as u32 * 4
}

fn branch(from: u32, to: u32) -> u32 {
    const B: u32 = 0xEA00_0000;
    let distance = to.wrapping_sub(from.wrapping_add(8));
    B | distance >> 2 & 0x00FF_FFFF
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arm::Target;

    #[test]
    fn branches_reach_their_target() {
        for (from, to) in [(0x0010_0000, 0x0010_1FF8), (0x0020_0000, 0x0010_0008), (0x0010_0004, 0x01F0_0000)]
        {
            assert_eq!(Target::of(branch(from, to), from), Some(Target::Jump(to)));
        }
    }

    #[test]
    fn only_the_empty_end_is_used() {
        let mut code = [0; 64];
        code[3] = 1;
        assert_eq!(unused_end(&code, 0x1000), 0x1030..0x1100, "手前を少し空ける");
        code[63] = 1;
        assert_eq!(unused_end(&code, 0x1000), 0x1100..0x1100);
        assert!(unused_end(&[], 0x1000).is_empty());
    }
}
