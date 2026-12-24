use core::sync::atomic::{AtomicBool, Ordering};

use super::ipc::{Session, header};
use super::shared_memory::{Access, SharedMemory};
use super::{Handle, Result, svc};

static IS_EMULATOR: AtomicBool = AtomicBool::new(false);

pub fn is_emulator() -> bool {
    IS_EMULATOR.load(Ordering::Relaxed)
}

pub fn detect() {
    const EMULATOR_INFORMATION: u32 = 0x20000;
    if svc::system_info(EMULATOR_INFORMATION).is_ok_and(|id| id != 0) {
        IS_EMULATOR.store(true, Ordering::Relaxed);
        if let Err(error) = svc::make_memory_writable() {
            crate::log!("ゲームの命令を書き換えられません: {error}");
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Picture {
    pub left: u32,
    pub right: u32,
    pub stride: u32,
    pub mode: u32,
}

pub struct Display {
    shared: SharedMemory,
    updated: Handle,
    own: usize,
}

impl Display {
    const SLOTS: usize = 4;
    const QUEUE_WORDS: usize = 0x40 / 4;

    pub fn connect() -> Result<Self> {
        const FLAGS: u32 = 1;
        const COPIED_HANDLE: u32 = 0;
        let gsp = Session::open_service("gsp::Gpu")?;
        let updated = svc::create_event()?;
        let request = [FLAGS, COPIED_HANDLE, updated.0];
        let [own, _descriptor, memory] = gsp.call::<{ header(0x13, 1, 2) }, 3, 3>(request)?;
        let shared = SharedMemory::map(Handle(memory), Access::ReadWrite)?;
        core::mem::forget(gsp);
        Ok(Self { shared, updated, own: own as usize % Self::SLOTS })
    }

    pub fn picture(&self, panel: usize) -> Option<Picture> {
        const INFO: usize = 0x200 / 4;
        const SLOT_WORDS: usize = 0x80 / 4;
        const PANEL_WORDS: usize = 0x40 / 4;
        const ENTRY_WORDS: usize = 7;
        let others = (0..Self::SLOTS).filter(|slot| *slot != self.own);
        others.into_iter().find_map(|slot| {
            let info = INFO + slot * SLOT_WORDS + panel * PANEL_WORDS;
            let newest = self.shared.word(info) as usize & 1;
            let word = |index| self.shared.word(info + 1 + newest * ENTRY_WORDS + index);
            let picture = Picture { left: word(1), right: word(2), stride: word(3), mode: word(4) };
            (picture.left != 0).then_some(picture)
        })
    }

    pub fn wait(&self, nanoseconds: i64) -> bool {
        const COUNT: u32 = 0xFF << 8;
        let _ = svc::wait_synchronization(self.updated, nanoseconds);
        let queue = self.own * Self::QUEUE_WORDS;
        let is_updated = self.shared.word(queue) & COUNT != 0;
        self.shared.set_word(queue, 0);
        is_updated
    }
}
