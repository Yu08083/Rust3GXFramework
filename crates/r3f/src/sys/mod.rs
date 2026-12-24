pub mod emulator;
pub mod fs;
pub mod input;
pub mod ipc;
pub mod loader;
mod shared_memory;
pub mod svc;

use core::fmt;

pub use emulator::is_emulator;

pub type Result<T> = core::result::Result<T, ResultCode>;

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct ResultCode(pub u32);

impl ResultCode {
    pub(crate) fn check(code: u32) -> Result<()> {
        if (code as i32) < 0 { Err(Self(code)) } else { Ok(()) }
    }
}

impl fmt::Debug for ResultCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "0x{:08X}", self.0)
    }
}

impl fmt::Display for ResultCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(transparent)]
pub struct Handle(pub u32);

impl Handle {
    pub const CURRENT_PROCESS: Self = Self(0xFFFF_8001);
}

pub const fn physical(address: u32) -> usize {
    (address | 1 << 31) as usize
}

pub fn is_new_3ds() -> bool {
    const APP_MEMORY_TYPE: *const u32 = 0x1FF8_0030 as *const u32;
    const NEW_3DS: u32 = 6;
    unsafe { APP_MEMORY_TYPE.read_volatile() >= NEW_3DS }
}

pub fn milliseconds_since_1900() -> u64 {
    #[derive(Clone, Copy)]
    #[repr(C)]
    struct Reference {
        milliseconds: u64,
        ticks: u64,
        ticks_per_second: u64,
        _drift: i64,
    }
    const COUNT: *const u32 = 0x1FF8_1000 as *const u32;
    const REFERENCES: *const Reference = 0x1FF8_1020 as *const Reference;
    let count = || unsafe { COUNT.read_volatile() };
    loop {
        let before = count();
        let reference = unsafe { REFERENCES.add(before as usize & 1).read_volatile() };
        if count() == before {
            let elapsed = svc::system_tick() - reference.ticks;
            return reference.milliseconds + elapsed * 1000 / reference.ticks_per_second.max(1);
        }
    }
}

pub(crate) struct GameStatus(Option<*const u32>);

impl GameStatus {
    pub fn locate() -> Self {
        const STATUS: u32 = 0x1FF8_00F0;
        let locate = || physical(svc::physical_address(STATUS)) as *const u32;
        Self((!is_emulator()).then(locate))
    }

    pub fn is_foreground(&self) -> bool {
        const RUNNING: u32 = 1;
        let Some(status) = self.0 else { return true };
        let status = unsafe { status.read_volatile() };
        status & 0xFFFF == RUNNING
    }
}
