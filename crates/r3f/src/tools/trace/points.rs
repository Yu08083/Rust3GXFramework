use core::cell::UnsafeCell;
use core::ptr::null_mut;
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering};

use super::record::{Record, current_thread};
use crate::arm::Registers;
use crate::exception::FaultKind;
use crate::hook::HookError;
use crate::probe::Probe;
use crate::sync::{Gate, Mutex, MutexGuard};

pub const TRACES: usize = 8;
pub const WATCHES: usize = 2;
const STEPS: usize = 4;

pub struct Point {
    probe: Probe,
    address: AtomicU32,
    stops: AtomicBool,
    register: AtomicU32,
    value: AtomicU32,
}

const ANY: u32 = u32::MAX;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Condition {
    pub register: usize,
    pub value: u32,
}

macro_rules! points {
    ($($index:literal)*) => { [$(Point::new(|registers| on_hit($index, registers))),*] };
}
static POINTS: [Point; TRACES + STEPS] = points!(0 1 2 3 4 5 6 7 8 9 10 11);

type Records = [Option<Record>; TRACES + WATCHES];

static RECORDS: Mutex<Records> = Mutex::new([const { None }; TRACES + WATCHES]);

pub fn hold_records() -> impl Drop {
    RECORDS.lock()
}

pub fn records() -> MutexGuard<'static, Records> {
    RECORDS.lock()
}

impl Point {
    const fn new(action: fn(&mut Registers)) -> Self {
        Self {
            probe: Probe::new(action),
            address: AtomicU32::new(0),
            stops: AtomicBool::new(false),
            register: AtomicU32::new(ANY),
            value: AtomicU32::new(0),
        }
    }

    pub fn address(&self) -> Option<u32> {
        Some(self.address.load(Ordering::Relaxed)).filter(|address| *address != 0)
    }

    pub fn stops(&self) -> bool {
        self.stops.load(Ordering::Relaxed)
    }

    pub fn set_stops(&self, stops: bool) {
        self.stops.store(stops, Ordering::Relaxed);
    }

    pub fn condition(&self) -> Option<Condition> {
        let register = self.register.load(Ordering::Relaxed);
        (register != ANY)
            .then(|| Condition { register: register as usize, value: self.value.load(Ordering::Relaxed) })
    }

    pub fn set_condition(&self, condition: Option<Condition>) {
        self.value.store(condition.map_or(0, |condition| condition.value), Ordering::Relaxed);
        let register = condition.map_or(ANY, |condition| condition.register as u32);
        self.register.store(register, Ordering::Relaxed);
    }

    fn install(&'static self, address: u32) -> Result<(), HookError> {
        self.probe.install(address)?;
        self.address.store(address, Ordering::Relaxed);
        Ok(())
    }

    fn remove(&self) {
        self.probe.disable();
        self.stops.store(false, Ordering::Relaxed);
        self.set_condition(None);
        self.address.store(0, Ordering::Relaxed);
    }
}

pub fn original_place(address: u32) -> Option<u32> {
    POINTS.iter().find(|point| point.probe.runs(address)).and_then(Point::address)
}

pub fn traces() -> impl Iterator<Item = (usize, &'static Point)> {
    POINTS[..TRACES].iter().enumerate().filter(|(_, point)| point.address().is_some())
}

pub fn find(address: u32) -> Option<(usize, &'static Point)> {
    traces().find(|(_, point)| point.address() == Some(address))
}

pub fn trace(address: u32) -> Result<(usize, &'static Point), TraceError> {
    if let Some(known) = find(address) {
        return Ok(known);
    }
    let is_free = |(_, point): &(usize, &Point)| point.address().is_none();
    let (index, point) = POINTS[..TRACES].iter().enumerate().find(is_free).ok_or(TraceError::TooMany)?;
    records()[index].get_or_insert_with(Record::new).clear();
    point.install(address).map_err(TraceError::Hook)?;
    Ok((index, point))
}

pub enum TraceError {
    TooMany,
    Hook(HookError),
}

impl core::fmt::Display for TraceError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::TooMany => write!(f, "一度に記録できるのは{TRACES}か所までです。"),
            Self::Hook(error) => error.fmt(f),
        }
    }
}

pub fn remove(index: usize) {
    POINTS[index].remove();
}

fn on_hit(index: usize, registers: &mut Registers) {
    let point = &POINTS[index];
    let is_wanted = point.condition().is_none_or(|wanted| registers.get(wanted.register) == wanted.value);
    if is_wanted
        && index < TRACES
        && let Some(record) = &mut records()[index]
    {
        record.add(registers.lr, registers, || (registers.lr, true));
    }
    if (is_wanted && point.stops()) || is_goal(registers) {
        stop(registers, point.probe.end(), None);
    }
}

static STOPPED: AtomicPtr<Registers> = AtomicPtr::new(null_mut());
static STOPPED_THREAD: AtomicU32 = AtomicU32::new(0);
static STOPPED_END: AtomicU32 = AtomicU32::new(0);
static TURN: Mutex<()> = Mutex::new(());
static GATE: Gate = Gate::new();
static CAN_STOP: AtomicBool = AtomicBool::new(true);

static GOAL: AtomicU32 = AtomicU32::new(0);
static GOAL_THREAD: AtomicU32 = AtomicU32::new(0);

fn is_goal(registers: &Registers) -> bool {
    GOAL.load(Ordering::Relaxed) == registers.pc && GOAL_THREAD.load(Ordering::Relaxed) == current_thread()
}

pub fn stop(registers: &mut Registers, end: u32, crash: Option<Crash>) {
    let _turn = TURN.lock();
    let goal_thread = GOAL_THREAD.load(Ordering::Relaxed);
    if crash.is_none() && goal_thread != 0 && goal_thread != current_thread() {
        return;
    }
    unsafe { *CRASH.0.get() = crash };
    GATE.close();
    STOPPED_THREAD.store(current_thread(), Ordering::Relaxed);
    STOPPED_END.store(end, Ordering::Relaxed);
    STOPPED.store(registers, Ordering::SeqCst);
    if CAN_STOP.load(Ordering::SeqCst) {
        GATE.wait();
    }
    STOPPED.store(null_mut(), Ordering::SeqCst);
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Crash {
    pub kind: FaultKind,
    pub address: u32,
}

struct CrashCell(UnsafeCell<Option<Crash>>);
unsafe impl Sync for CrashCell {}
static CRASH: CrashCell = CrashCell(UnsafeCell::new(None));

pub fn crash() -> Option<Crash> {
    if is_stopped() { unsafe { *CRASH.0.get() } } else { None }
}

pub fn is_stopped() -> bool {
    !STOPPED.load(Ordering::Relaxed).is_null()
}

pub fn stopped() -> Option<Registers> {
    unsafe { STOPPED.load(Ordering::SeqCst).as_ref().copied() }
}

pub fn set_stopped(registers: &Registers) {
    if let Some(stopped) = unsafe { STOPPED.load(Ordering::SeqCst).as_mut() } {
        *stopped = *registers;
    }
}

pub fn resume() {
    STOPPED.store(null_mut(), Ordering::SeqCst);
    GATE.open();
}

pub fn resume_until(address: u32) -> Result<(), StepError> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    finish_step();
    if stopped().is_some_and(|now| now.pc < address && address < STOPPED_END.load(Ordering::Relaxed)) {
        return Err(StepError::TooClose);
    }
    if find(address).is_none() {
        let index = NEXT.fetch_add(1, Ordering::Relaxed) as usize % STEPS;
        POINTS[TRACES + index].install(address).map_err(StepError::Hook)?;
    }
    GOAL_THREAD.store(STOPPED_THREAD.load(Ordering::Relaxed), Ordering::Relaxed);
    GOAL.store(address, Ordering::Relaxed);
    resume();
    Ok(())
}

pub enum StepError {
    TooClose,
    Hook(HookError),
}

pub fn finish_step() {
    GOAL.store(0, Ordering::Relaxed);
    GOAL_THREAD.store(0, Ordering::Relaxed);
    for step in POINTS[TRACES..].iter().filter(|step| step.address().is_some()) {
        step.remove();
    }
}

pub fn abandon() {
    CAN_STOP.store(false, Ordering::SeqCst);
    resume();
}

pub fn can_stop() -> bool {
    CAN_STOP.load(Ordering::SeqCst)
}
