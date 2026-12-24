use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicU32, Ordering};

use crate::arm::{self, JUMP_TO_NEXT_WORD, Registers, RelocateError, relocate};
use crate::code::{self, Kind, read_code};
use crate::hook::HookError;
use crate::process::{game_code, read};
use crate::running;
use crate::sys::svc;

pub struct Probe {
    action: fn(&mut Registers),
    address: AtomicU32,
    end: AtomicU32,
    emulated: AtomicU32,
    code: Code,
}

struct Code(UnsafeCell<[u32; Code::WORDS]>);

unsafe impl Sync for Code {}

impl Code {
    const WORDS: usize = 16;
    const REST: usize = 6;

    fn start(&self) -> u32 {
        self.0.get() as usize as u32
    }

    fn rest(&self) -> u32 {
        self.start() + Self::REST as u32 * 4
    }
}

impl Probe {
    pub const fn new(action: fn(&mut Registers)) -> Self {
        Self {
            action,
            address: AtomicU32::new(0),
            end: AtomicU32::new(0),
            emulated: AtomicU32::new(0),
            code: Code(UnsafeCell::new([0; Code::WORDS])),
        }
    }

    pub fn enable(&'static self, address: u32) -> bool {
        running::record(self.install(address))
    }

    pub fn disable(&self) {
        code::restore(|rewrite| rewrite.kind == self.kind());
    }

    pub(crate) fn runs(&self, address: u32) -> bool {
        (self.code.rest()..self.code.start() + size_of::<Code>() as u32).contains(&address)
    }

    pub(crate) fn end(&self) -> u32 {
        self.end.load(Ordering::Relaxed)
    }

    fn kind(&self) -> Kind {
        Kind::Jump(self.code.start())
    }

    pub(crate) fn install(&'static self, address: u32) -> Result<(), HookError> {
        if code::is_active(address, self.kind()) {
            return Ok(());
        }
        if address & 1 != 0 {
            return Err(HookError::Thumb);
        }
        if game_code().is_some_and(|(start, code)| {
            let before = code.get(..(address.wrapping_sub(start) / 4) as usize);
            before.is_some_and(arm::is_in_exclusive_access)
        }) {
            return Err(HookError::Exclusive);
        }
        self.disable();
        let jump = code::jump(address, self.code.start());
        let original = read_code(address, jump.len())?;
        let (rest, emulated) = match relocate(address, &original, read) {
            Ok(rest) => (rest, 0),
            Err(RelocateError::Unsupported { word }) if arm::writes_pc(word) && original.len() == 1 => {
                (alloc::vec::Vec::new(), word)
            }
            Err(error) => return Err(error.into()),
        };
        self.address.store(address, Ordering::Relaxed);
        self.end.store(address + original.len() as u32 * 4, Ordering::Relaxed);
        self.emulated.store(emulated, Ordering::Relaxed);
        self.write_code(&rest);
        Ok(code::rewrite(address, &jump, self.kind())?)
    }

    fn write_code(&'static self, rest: &[u32]) {
        const MAKE_ROOM_FOR_PC: u32 = 0xE24D_D004;
        const PUSH_REGISTERS: u32 = 0xE92D_5FFF;
        const LOAD_PROBE: u32 = 0xE59F_0004;
        let probe = core::ptr::from_ref(self) as usize as u32;
        let entry = [
            MAKE_ROOM_FOR_PC,
            PUSH_REGISTERS,
            LOAD_PROBE,
            JUMP_TO_NEXT_WORD,
            enter as extern "C" fn() as usize as u32,
            probe,
        ];
        assert!(entry.len() == Code::REST && entry.len() + rest.len() <= Code::WORDS);
        let start = self.code.0.get().cast::<u32>();
        for (index, word) in entry.iter().chain(rest).enumerate() {
            unsafe { start.add(index).write_volatile(*word) };
        }
        let size = size_of::<Code>() as u32;
        svc::flush_data_cache(self.code.start(), size);
        svc::invalidate_instruction_cache(self.code.start(), size);
    }

    fn hit(&'static self, registers: &mut Registers) {
        let address = self.address.load(Ordering::Relaxed);
        registers.pc = address;
        (self.action)(registers);
        if registers.pc != address {
            return;
        }
        registers.pc = match self.emulated.load(Ordering::Relaxed) {
            0 => self.code.rest(),
            word => arm::next(word, registers, read).unwrap_or(0),
        };
    }
}

extern "C" fn hit(probe: &'static Probe, registers: &mut Registers) {
    probe.hit(registers);
}

#[cfg(target_arch = "arm")]
#[unsafe(naked)]
extern "C" fn enter() {
    core::arch::naked_asm!(
        "mrs r1, cpsr",
        "vmrs r2, fpscr",
        "add r3, sp, #60",
        "push {{r1, r2, r3}}",
        "vpush {{d0-d7}}",
        "mov r3, #0x03000000",
        "vmsr fpscr, r3",
        "mov r1, sp",
        "mov r4, sp",
        "bic sp, sp, #7",
        "bl {hit}",
        "mov sp, r4",
        "vpop {{d0-d7}}",
        "pop {{r1, r2, r3}}",
        "vmsr fpscr, r2",
        "msr apsr_nzcvqg, r1",
        "pop {{r0-r12, lr}}",
        "pop {{pc}}",
        hit = sym hit,
    )
}

#[cfg(not(target_arch = "arm"))]
extern "C" fn enter() {}
