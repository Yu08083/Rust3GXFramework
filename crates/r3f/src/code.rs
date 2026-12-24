mod slots;

use alloc::vec::Vec;
use core::fmt;

pub(crate) use slots::jump;

use crate::pause::pause;
use crate::process::{read, write};
use crate::running;
use crate::sync::Local;
use crate::sys::svc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RewriteError {
    NotMapped,
    Misaligned,
    Conflict,
}

impl fmt::Display for RewriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotMapped => "書き換え先のアドレスに、ゲームのメモリがありません",
            Self::Misaligned => "書き換え先のアドレスが4の倍数ではありません",
            Self::Conflict => "他のチートが同じ場所を書き換えています",
        })
    }
}

pub(crate) struct Rewrite {
    pub address: u32,
    original: Vec<u32>,
    pub replacement: Vec<u32>,
    pub owner: Option<u32>,
    pub kind: Kind,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    Patch,
    Jump(u32),
}

impl Rewrite {
    fn overlaps(&self, address: u32, count: usize) -> bool {
        let own_end = self.address + self.original.len() as u32 * 4;
        self.address < address + count as u32 * 4 && address < own_end
    }

    fn apply(&self) {
        replace(self.address, &self.original, &self.replacement);
    }

    fn revert(&self) {
        replace(self.address, &self.replacement, &self.original);
    }
}

static ACTIVE: Local<Vec<Rewrite>> = Local::new(Vec::new());

pub(crate) fn rewrite(address: u32, words: &[u32], kind: Kind) -> Result<(), RewriteError> {
    if !address.is_multiple_of(4) {
        return Err(RewriteError::Misaligned);
    }
    let original = read_code(address, words.len())?;
    ACTIVE.with(|active| {
        let is_taken = active.iter().any(|other| other.overlaps(address, words.len()));
        if is_taken || slots::overlaps(address, words.len()) {
            return Err(RewriteError::Conflict);
        }
        let (replacement, owner) = (words.to_vec(), running::owner());
        let rewrite = Rewrite { address, original, replacement, owner, kind };
        rewrite.apply();
        active.push(rewrite);
        Ok(())
    })
}

pub(crate) fn patch(address: u32, words: &[u32]) -> Result<(), RewriteError> {
    if is_applied(address, words) {
        return Ok(());
    }
    let owner = running::owner();
    restore(|other| other.kind == Kind::Patch && other.owner == owner && other.address == address);
    if holds(address, words) {
        return Ok(());
    }
    rewrite(address, words, Kind::Patch)
}

fn is_applied(address: u32, words: &[u32]) -> bool {
    let is_recorded = ACTIVE.with(|active| {
        active.iter().any(|rewrite| rewrite.address == address && rewrite.replacement == words)
    });
    is_recorded && holds(address, words)
}

pub(crate) fn is_active(address: u32, kind: Kind) -> bool {
    ACTIVE.with(|active| {
        let mut same = active.iter().filter(|rewrite| rewrite.address == address && rewrite.kind == kind);
        same.any(|rewrite| holds(address, &rewrite.replacement))
    })
}

pub(crate) fn original(address: u32) -> Option<u32> {
    ACTIVE.with(|active| {
        let rewrite = active.iter().find(|rewrite| rewrite.overlaps(address, 1))?;
        rewrite.original.get((address - rewrite.address) as usize / 4).copied()
    })
}

pub(crate) fn visible(address: u32) -> Option<u32> {
    let is_jump = |rewrite: &&Rewrite| rewrite.kind != Kind::Patch && rewrite.overlaps(address, 1);
    let hidden = ACTIVE.with(|active| {
        let rewrite = active.iter().find(is_jump)?;
        Some(rewrite.original[(address - rewrite.address) as usize / 4])
    });
    hidden.or_else(|| read(address))
}

pub(crate) fn hidden() -> Vec<(u32, u32)> {
    ACTIVE.with(|active| {
        let jumps = active.iter().filter(|rewrite| rewrite.kind != Kind::Patch);
        jumps.flat_map(|jump| (jump.address..).step_by(4).zip(jump.original.iter().copied())).collect()
    })
}

pub(crate) fn is_patched(address: u32) -> bool {
    let is_patch = |rewrite: &Rewrite| rewrite.kind == Kind::Patch && rewrite.overlaps(address, 1);
    ACTIVE.with(|active| active.iter().any(is_patch))
}

pub(crate) fn restore(selects: impl Fn(&Rewrite) -> bool) -> bool {
    ACTIVE.with(|active| {
        if !active.iter().any(&selects) {
            return false;
        }
        let _paused = pause();
        active.extract_if(.., |rewrite| selects(rewrite)).for_each(|rewrite| rewrite.revert());
        true
    })
}

pub(crate) fn suspend() {
    ACTIVE.with(|active| active.iter().for_each(Rewrite::revert));
}

pub(crate) fn resume() {
    ACTIVE.with(|active| active.iter().for_each(Rewrite::apply));
}

pub(crate) fn read_code(address: u32, count: usize) -> Result<Vec<u32>, RewriteError> {
    (address..).step_by(4).take(count).map(read).collect::<Option<_>>().ok_or(RewriteError::NotMapped)
}

fn holds(address: u32, words: &[u32]) -> bool {
    words.iter().zip((address..).step_by(4)).all(|(word, address)| read(address) == Some(*word))
}

fn replace(address: u32, expected: &[u32], words: &[u32]) {
    let _paused = pause();
    if !holds(address, expected) {
        return;
    }
    write_code(address, words);
}

fn write_code(address: u32, words: &[u32]) {
    for (word, address) in words.iter().zip((address..).step_by(4)) {
        write(address, *word);
    }
    let size = words.len() as u32 * 4;
    svc::flush_data_cache(address, size);
    svc::invalidate_instruction_cache(address, size);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlap_excludes_neighbours() {
        let (original, replacement) = (vec![0; 2], vec![0; 2]);
        let rewrite = Rewrite { address: 0x100, original, replacement, owner: None, kind: Kind::Patch };
        assert!(rewrite.overlaps(0x104, 2) && rewrite.overlaps(0xFC, 2) && rewrite.overlaps(0xFC, 9));
        assert!(!rewrite.overlaps(0x108, 1) && !rewrite.overlaps(0xF8, 2));
    }
}
