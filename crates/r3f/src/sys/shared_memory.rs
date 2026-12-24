use super::{Handle, Result, ResultCode, svc};

pub struct SharedMemory(*mut u32);

#[derive(Clone, Copy)]
#[repr(u32)]
pub enum Access {
    Read = 1,
    ReadWrite = 3,
}

impl SharedMemory {
    pub fn map(memory: Handle, access: Access) -> Result<Self> {
        const HIGHEST: u32 = 0x13FF_E000;
        const LOWEST: u32 = 0x1380_0000;
        const PAGE: usize = 0x1000;
        const FREE: u32 = 0;
        const NO_SPACE: ResultCode = ResultCode(0xD860_07F3);

        let is_free = |address: &u32| svc::query_memory(*address).is_ok_and(|region| region.state == FREE);
        let mut result = Err(NO_SPACE);
        for address in (LOWEST..=HIGHEST).rev().step_by(PAGE).filter(is_free).take(4) {
            result = svc::map_shared_memory(memory, address, access as u32)
                .map(|()| Self(address as usize as *mut u32));
            if result.is_ok() {
                break;
            }
        }
        svc::close_handle(memory);
        result
    }

    pub fn word(&self, index: usize) -> u32 {
        assert!(index < 1024);
        unsafe { self.0.add(index).read_volatile() }
    }

    pub fn set_word(&self, index: usize, value: u32) {
        assert!(index < 1024);
        unsafe { self.0.add(index).write_volatile(value) };
    }
}
