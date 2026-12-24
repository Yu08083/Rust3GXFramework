use super::emulator::is_emulator;
use super::ipc::{Session, header};
use super::shared_memory::{Access, SharedMemory};
use super::{Handle, Result, svc};

#[derive(Clone, Copy, Default)]
pub struct Extra {
    pub keys: u32,
    pub touch: Option<(u16, u16)>,
    pub circle_pad: (i16, i16),
    pub c_stick: (i16, i16),
}

pub struct Inputs {
    hid: SharedMemory,
    new_keys: Option<SharedMemory>,
}

impl Inputs {
    pub fn connect() -> Result<Self> {
        Ok(Self { hid: Self::connect_hid()?, new_keys: None })
    }

    fn connect_hid() -> Result<SharedMemory> {
        let hid = Session::open_service("hid:USER")?;
        let [_descriptor, memory, events @ ..] = hid.call::<{ header(0xA, 0, 0) }, 0, 7>([])?;
        for event in events {
            svc::close_handle(Handle(event));
        }
        SharedMemory::map(Handle(memory), Access::Read)
    }

    pub fn connect_new_keys(&mut self) -> Result<()> {
        const PERIOD: u32 = 10;
        let ir = Session::open_service("ir:rst")?;
        let [_descriptor, memory, event] = ir.call::<{ header(1, 0, 0) }, 0, 3>([])?;
        svc::close_handle(Handle(event));
        let _ = ir.call::<{ header(2, 2, 0) }, 2, 0>([PERIOD, 0]);
        self.new_keys = Some(SharedMemory::map(Handle(memory), Access::Read)?);
        core::mem::forget(ir);
        Ok(())
    }

    pub fn read(&self) -> Extra {
        const PAD: usize = 0;
        const PAD_ENTRIES: usize = 10;
        const TOUCH: usize = 42;
        const TOUCH_ENTRIES: usize = TOUCH + 8;
        const NEW_KEYS_ENTRIES: usize = 6;

        let mut extra = Extra::default();
        if let Some(index) = newest(&self.hid, PAD) {
            let entry = PAD_ENTRIES + index * 4;
            let readable = if is_emulator() { 0xF000_0FFF } else { 0xF000_0000 };
            extra.keys |= self.hid.word(entry) & readable;
            extra.circle_pad = position(self.hid.word(entry + 3));
        }
        if let Some(index) = newest(&self.hid, TOUCH) {
            let entry = TOUCH_ENTRIES + index * 2;
            if self.hid.word(entry + 1) != 0 {
                let (x, y) = position(self.hid.word(entry));
                extra.touch = Some((x as u16, y as u16));
                extra.keys |= 1 << 20;
            }
        }
        if let Some(memory) = &self.new_keys
            && let Some(index) = newest(memory, PAD)
        {
            let entry = NEW_KEYS_ENTRIES + index * 4;
            extra.keys |= memory.word(entry) & 0x0F00_C000;
            extra.c_stick = position(memory.word(entry + 3));
        }
        extra
    }
}

fn position(word: u32) -> (i16, i16) {
    (word as i16, (word >> 16) as i16)
}

fn newest(memory: &SharedMemory, section: usize) -> Option<usize> {
    const COUNT: u32 = 8;
    let index = memory.word(section + 4).min(COUNT - 1);
    let is_empty = index == 0
        && memory.word(section) == memory.word(section + 2)
        && memory.word(section + 1) == memory.word(section + 3);
    (!is_empty).then_some(index as usize)
}
