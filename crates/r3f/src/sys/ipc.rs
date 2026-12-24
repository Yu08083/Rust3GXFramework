use super::{Handle, Result, svc};

pub struct Session(Handle);

impl Session {
    pub fn connect(port: &core::ffi::CStr) -> Result<Self> {
        svc::connect_to_port(port).map(Self)
    }

    pub fn open_service(name: &str) -> Result<Self> {
        const DO_NOT_WAIT: u32 = 1;
        let manager = Self::connect(c"srv:")?;
        manager.call::<{ header(1, 0, 2) }, 2, 0>([CURRENT_PROCESS_ID, 0])?;

        let mut text = [0; 8];
        text[..name.len()].copy_from_slice(name.as_bytes());
        let [low, high] =
            [0, 4].map(|at| u32::from_le_bytes([text[at], text[at + 1], text[at + 2], text[at + 3]]));
        let [_descriptor, session] =
            manager.call::<{ header(5, 4, 0) }, 4, 2>([low, high, name.len() as u32, DO_NOT_WAIT])?;
        Ok(Self(Handle(session)))
    }

    pub fn from_handle(handle: Handle) -> Self {
        Self(handle)
    }

    pub fn call<const HEADER: u32, const N: usize, const M: usize>(
        &self,
        parameters: [u32; N],
    ) -> Result<[u32; M]> {
        const COMMAND_BUFFER: usize = 0x20;
        const COMMAND_WORDS: usize = 64;
        const {
            assert!(parameter_count(HEADER) == N, "引数の個数がヘッダーと合いません");
            assert!(N < COMMAND_WORDS && M + 2 <= COMMAND_WORDS, "IPCの上限を超えています");
        }

        unsafe {
            let buffer = svc::thread_local_storage().add(COMMAND_BUFFER);
            buffer.write_volatile(HEADER);
            for (index, value) in parameters.into_iter().enumerate() {
                buffer.add(1 + index).write_volatile(value);
            }
            svc::send_sync_request(self.0)?;
            super::ResultCode::check(buffer.add(1).read_volatile())?;
            Ok(core::array::from_fn(|index| buffer.add(2 + index).read_volatile()))
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        svc::close_handle(self.0);
    }
}

pub const fn header(command: u16, normal: u32, translate: u32) -> u32 {
    (command as u32) << 16 | normal << 6 | translate
}

pub const fn parameter_count(header: u32) -> usize {
    ((header >> 6 & 0x3F) + (header & 0x3F)) as usize
}

pub const CURRENT_PROCESS_ID: u32 = 0x20;

pub fn readable_buffer(data: &[u8]) -> [u32; 2] {
    const READABLE_BUFFER: u32 = 0x8 | 0x2;
    [(data.len() as u32) << 4 | READABLE_BUFFER, data.as_ptr() as usize as u32]
}

pub fn writable_buffer(data: &mut [u8]) -> [u32; 2] {
    const WRITABLE_BUFFER: u32 = 0x8 | 0x4;
    [(data.len() as u32) << 4 | WRITABLE_BUFFER, data.as_mut_ptr() as usize as u32]
}

pub fn shared_buffer(data: &mut [u8]) -> [u32; 2] {
    const SHARED_BUFFER: u32 = 0x8 | 0x4 | 0x2;
    [(data.len() as u32) << 4 | SHARED_BUFFER, data.as_mut_ptr() as usize as u32]
}

pub fn static_buffer(id: u32, data: &[u8]) -> [u32; 2] {
    const STATIC_BUFFER: u32 = 0x2;
    [(data.len() as u32) << 14 | id << 10 | STATIC_BUFFER, data.as_ptr() as usize as u32]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_packs_command_and_counts() {
        assert_eq!(header(9, 0, 0), 0x0009_0000);
        assert_eq!(header(7, 1, 4), 0x0007_0044);
        assert_eq!(parameter_count(header(7, 1, 4)), 5);
    }
}
