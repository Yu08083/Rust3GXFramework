use core::ops::Range;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use super::points::{Crash, TRACES, WATCHES, can_stop, original_place, records, stop};
use super::record::Record;
use crate::arm::{Access, Registers, Target, access, leaves_function, written};
use crate::exception;
use crate::process::{Process, code_range, read_mapped};
use crate::settings::settings;
use crate::sys::{is_emulator, svc};

pub struct Watch {
    address: AtomicU32,
    size: AtomicU32,
    kind: AtomicU32,
    stops: AtomicBool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
#[repr(u32)]
pub enum AccessKind {
    Read = 1,
    Write = 2,
    Both = 3,
}

const PLUGIN: Range<u32> = 0x0600_0000..0x0800_0000;

static LIST: [Watch; WATCHES] = [const {
    Watch {
        address: AtomicU32::new(0),
        size: AtomicU32::new(0),
        kind: AtomicU32::new(0),
        stops: AtomicBool::new(false),
    }
}; WATCHES];

impl Watch {
    pub fn address(&self) -> Option<u32> {
        Some(self.address.load(Ordering::Relaxed)).filter(|address| *address != 0)
    }

    pub fn size(&self) -> u32 {
        self.size.load(Ordering::Relaxed)
    }

    pub fn kind(&self) -> AccessKind {
        match self.kind.load(Ordering::Relaxed) {
            1 => AccessKind::Read,
            2 => AccessKind::Write,
            _ => AccessKind::Both,
        }
    }

    pub fn stops(&self) -> bool {
        self.stops.load(Ordering::Relaxed)
    }

    pub fn set_stops(&self, stops: bool) {
        self.stops.store(stops, Ordering::Relaxed);
    }
}

pub fn watches() -> impl Iterator<Item = (usize, &'static Watch)> {
    LIST.iter().enumerate().filter(|(_, watch)| watch.address().is_some())
}

pub enum WatchError {
    Emulator,
    TooMany,
    Refused(crate::sys::ResultCode),
}

impl core::fmt::Display for WatchError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Emulator => f.write_str("エミュレーターには、この機能がありません。実機で使ってください。"),
            Self::TooMany => write!(f, "一度に監視できるのは{WATCHES}か所までです。"),
            Self::Refused(error) => write!(f, "監視を始められませんでした（{error}）。"),
        }
    }
}

pub fn watch(address: u32, size: u32, kind: AccessKind) -> Result<usize, WatchError> {
    if is_emulator() {
        return Err(WatchError::Emulator);
    }
    let is_free = |(_, watch): &(usize, &Watch)| watch.address().is_none();
    let (index, watch) = LIST.iter().enumerate().find(is_free).ok_or(WatchError::TooMany)?;
    records()[TRACES + index].get_or_insert_with(Record::new).clear();
    watch.size.store(size, Ordering::Relaxed);
    watch.kind.store(kind as u32, Ordering::Relaxed);
    watch.stops.store(false, Ordering::Relaxed);
    watch.address.store(address, Ordering::Relaxed);
    let result = start(index);
    if let Err(error) = result {
        remove(index);
        return Err(WatchError::Refused(error));
    }
    Ok(index)
}

pub fn remove(index: usize) {
    svc::clear_watchpoint(index);
    LIST[index].address.store(0, Ordering::Relaxed);
    update_catching();
}

static CATCHES_CRASHES: AtomicBool = AtomicBool::new(false);

pub fn update_catching() {
    let catches_crashes = settings(|settings| settings.catches_crashes) && !is_emulator();
    CATCHES_CRASHES.store(catches_crashes, Ordering::Relaxed);
    exception::catch_game(catches_crashes || watches().next().is_some());
}

pub fn on_crash(crash: Crash, registers: &mut Registers) -> bool {
    if !CATCHES_CRASHES.load(Ordering::Relaxed) || !can_stop() || PLUGIN.contains(&registers.pc) {
        return false;
    }
    stop(registers, 0, Some(crash));
    true
}

pub fn give_up() {
    CATCHES_CRASHES.store(false, Ordering::Relaxed);
}

fn start(index: usize) -> crate::sys::Result<()> {
    let watch = &LIST[index];
    let address = watch.address.load(Ordering::Relaxed);
    let code = code_range();
    CODE_START.store(code.start, Ordering::Relaxed);
    CODE_END.store(code.end, Ordering::Relaxed);
    exception::catch_game(true);
    svc::enable_watchpoints()?;
    svc::set_watchpoint(index, address & !3, control(index, address, watch.size(), watch.kind()))
}

fn control(index: usize, address: u32, size: u32, kind: AccessKind) -> u32 {
    const ENABLED: u32 = 1;
    const USER_MODE: u32 = 2 << 1;
    const LINKED: u32 = 1 << 20;
    const FIRST_CONDITION: u32 = 4;
    let bytes = ((1 << size) - 1) << (address & 3);
    ENABLED | USER_MODE | (kind as u32) << 3 | bytes << 5 | (FIRST_CONDITION + index as u32) << 16 | LINKED
}

pub fn suspend() {
    for (index, _) in watches() {
        svc::clear_watchpoint(index);
    }
    exception::catch_game(false);
}

pub fn resume() {
    for (index, _) in watches() {
        let _ = start(index);
    }
    update_catching();
}

pub fn on_access(address: u32, registers: &mut Registers) {
    let place = original_place(registers.pc);
    if place.is_none() && PLUGIN.contains(&registers.pc) {
        return;
    }
    let is_near =
        |(_, watch): &(usize, &Watch)| watch.address().is_some_and(|wanted| wanted & !3 == address & !3);
    let Some((index, watch)) = watches().find(is_near).or_else(|| watches().next()) else { return };
    if let Some(record) = &mut records()[TRACES + index] {
        let find = || find_accessor(watch, registers).unwrap_or((registers.pc.wrapping_sub(4), false));
        record.add(registers.pc, registers, || place.map_or_else(find, |place| (place, true)));
    }
    if watch.stops() {
        stop(registers, 0, None);
    }
}

fn find_accessor(watch: &Watch, registers: &Registers) -> Option<(u32, bool)> {
    let wanted = watch.address()?;
    let mut guess = None;
    let mut places = [(registers.pc, 0); 32];
    let (mut checked, mut count) = (0, 1);
    while checked < count {
        let (next, lost) = places[checked];
        checked += 1;
        for place in predecessors(next) {
            let Some(word) = read_code(place) else { continue };
            let found = access(word, &Registers { pc: place, ..*registers }, lost);
            match found.filter(|found| watch.kind().includes(*found)) {
                Some(found) if found.contains(wanted) => return Some((place, true)),
                Some(Access { address: None, .. }) if guess.is_none() => guess = Some((place, false)),
                _ => {}
            }
            if count < places.len() && !places[..count].iter().any(|(other, _)| *other == place) {
                places[count] = (place, lost | written(word));
                count += 1;
            }
        }
    }
    guess
}

fn predecessors(place: u32) -> impl Iterator<Item = u32> {
    const SPAN: u32 = 512;
    let above = place.wrapping_sub(4);
    let word = read_code(above);
    let is_jump = |word: u32| word >> 24 == 0xEA || leaves_function(word);
    let called = match word.and_then(|word| Target::of(word, above)) {
        Some(Target::Call(function)) if function & 1 == 0 => Some(function),
        _ => None,
    };
    let around = (place.saturating_sub(SPAN * 4)..place.saturating_add(SPAN * 4)).step_by(4);
    let jumps = around.filter(move |source| {
        read_code(*source).is_some_and(|word| Target::of(word, *source) == Some(Target::Jump(place)))
    });
    let body =
        called.into_iter().flat_map(|function| (function..function.saturating_add(SPAN * 4)).step_by(4));
    let exits = body.filter(|place| read_code(*place).is_some_and(leaves_function));
    word.is_some_and(|word| !is_jump(word)).then_some(above).into_iter().chain(jumps).chain(exits)
}

static CODE_START: AtomicU32 = AtomicU32::new(0);
static CODE_END: AtomicU32 = AtomicU32::new(0);

fn read_code(address: u32) -> Option<u32> {
    let range = CODE_START.load(Ordering::Relaxed)..CODE_END.load(Ordering::Relaxed);
    if range.contains(&address) {
        return Some(unsafe { read_mapped(address) });
    }
    Process::read32(address)
}

impl AccessKind {
    fn includes(self, access: Access) -> bool {
        match self {
            Self::Read => access.reads,
            Self::Write => access.writes,
            Self::Both => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_follow_the_cpu_manual() {
        assert_eq!(control(0, 0x0800_0000, 4, AccessKind::Write), 0x0014_01F5);
        assert_eq!(control(1, 0x0800_0002, 2, AccessKind::Read), 0x0015_018D);
        assert_eq!(control(0, 0x0800_0003, 1, AccessKind::Both), 0x0014_011D);
    }
}
