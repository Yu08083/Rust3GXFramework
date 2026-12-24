use core::sync::atomic::{AtomicU32, Ordering};

use crate::arm::Registers;
use crate::sync::is_plugin_thread;
use crate::sys::svc;
use crate::tools;

#[repr(C)]
pub(crate) struct Fault {
    kind: u32,
    status: u32,
    pub address: u32,
    _vfp: [u32; 3],
}

#[repr(C)]
struct CpuRegisters {
    r: [u32; 13],
    sp: u32,
    lr: u32,
    pc: u32,
    cpsr: u32,
}

impl Fault {
    pub fn is_watchpoint(&self) -> bool {
        const DATA_ABORT: u32 = 1;
        const STATUS: u32 = 0x40F;
        const DEBUG_EVENT: u32 = 2;
        self.kind & 0xFF == DATA_ABORT && self.status & STATUS == DEBUG_EVENT
    }

    pub fn kind(&self) -> FaultKind {
        const WRITE: u32 = 1 << 11;
        match self.kind & 0xFF {
            0 => FaultKind::Execute,
            1 if self.status & WRITE != 0 => FaultKind::Write,
            1 => FaultKind::Read,
            2 => FaultKind::Undefined,
            _ => FaultKind::Fraction,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum FaultKind {
    Execute,
    Read,
    Write,
    Undefined,
    Fraction,
}

struct Settings(*mut u32);

impl Settings {
    const OFFSET: usize = 0x40 / 4;

    fn of(storage: u32) -> Self {
        Self((storage as usize as *mut u32).wrapping_add(Self::OFFSET))
    }

    fn read(&self) -> [u32; 3] {
        [0, 1, 2].map(|index| unsafe { self.0.add(index).read_volatile() })
    }

    fn write(&self, values: [u32; 3]) {
        for (index, value) in values.into_iter().enumerate().rev() {
            unsafe { self.0.add(index).write_volatile(value) };
        }
    }
}

fn own_settings() -> [u32; 3] {
    const FAULTING_STACK: u32 = 1;
    const ON_HANDLER_STACK: u32 = 0;
    [enter as extern "C" fn() as usize as u32, FAULTING_STACK, ON_HANDLER_STACK]
}

static MAIN_STORAGE: AtomicU32 = AtomicU32::new(0);
static ORIGINAL: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];

pub(crate) fn remember_main_thread() {
    MAIN_STORAGE.store(svc::thread_local_storage() as usize as u32, Ordering::Relaxed);
}

pub(crate) fn protect_plugin_thread() {
    Settings::of(svc::thread_local_storage() as usize as u32).write(own_settings());
}

pub(crate) fn catch_game(is_on: bool) {
    let settings = Settings::of(MAIN_STORAGE.load(Ordering::Relaxed));
    let (now, own) = (settings.read(), own_settings());
    if is_on && now != own {
        ORIGINAL.iter().zip(now).for_each(|(place, value)| place.store(value, Ordering::Relaxed));
        settings.write(own);
    } else if !is_on && now == own {
        settings.write([0, 1, 2].map(|index| ORIGINAL[index].load(Ordering::Relaxed)));
    }
}

extern "C" fn on_exception(fault: &Fault, cpu: &mut CpuRegisters, s: &mut [f32; 16], fpscr: u32) {
    let CpuRegisters { r, sp, lr, pc, cpsr } = *cpu;
    if is_plugin_thread() {
        if !fault.is_watchpoint() {
            panic!("{:?} error at {:08X} (pc={pc:08X}, lr={lr:08X})", fault.kind(), fault.address);
        }
        return;
    }
    let mut registers = Registers { s: *s, cpsr, fpscr, sp, r, lr, pc };
    if !tools::on_exception(fault, &mut registers) {
        catch_game(false);
    }
    *s = registers.s;
    let Registers { r, lr, pc, cpsr, .. } = registers;
    *cpu = CpuRegisters { r, sp, lr, pc, cpsr };
}

#[cfg(target_arch = "arm")]
#[unsafe(naked)]
extern "C" fn enter() {
    core::arch::naked_asm!(
        "cmp r0, sp",
        "movlo sp, r0",
        "bic sp, sp, #7",
        "vmrs r3, fpscr",
        "mov r4, r1",
        "mov r5, r3",
        "vpush {{d0-d7}}",
        "mov r2, #0x03000000",
        "vmsr fpscr, r2",
        "mov r2, sp",
        "bl {on_exception}",
        "vpop {{d0-d7}}",
        "vmsr fpscr, r5",
        "mov r0, r4",
        "ldr r1, [r0, #52]",
        "ldr r2, [r0]",
        "ldr r3, [r0, #60]",
        "ldr r4, [r0, #64]",
        "ldr lr, [r0, #56]",
        "tst r4, #0x20",
        "orrne r3, r3, #1",
        "msr apsr_nzcvqg, r4",
        "stmdb r1!, {{r2, r3}}",
        "mov sp, r1",
        "ldmib r0, {{r1-r12}}",
        "pop {{r0, pc}}",
        on_exception = sym on_exception,
    )
}

#[cfg(not(target_arch = "arm"))]
extern "C" fn enter() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faults_are_told_apart() {
        let fault = |kind, status| Fault { kind, status, address: 0, _vfp: [0; 3] };
        assert!(fault(1, 0x0002).is_watchpoint() && fault(0xAB00_0001, 0x0802).is_watchpoint());
        assert!(!fault(1, 0x0007).is_watchpoint() && !fault(0, 0x0002).is_watchpoint());
        assert!(!fault(1, 0x0402).is_watchpoint());
        let kinds =
            [(0, 5), (1, 7), (1, 0x807), (2, 0), (3, 0)].map(|(kind, status)| fault(kind, status).kind());
        use FaultKind::*;
        assert_eq!(kinds, [Execute, Read, Write, Undefined, Fraction]);
    }

    #[test]
    fn layouts_match_the_kernel() {
        assert_eq!((size_of::<Fault>(), size_of::<CpuRegisters>()), (24, 68));
        assert_eq!(core::mem::offset_of!(CpuRegisters, sp), 52);
        assert_eq!(core::mem::offset_of!(CpuRegisters, cpsr), 64);
    }
}
