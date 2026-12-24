use super::ipc::{CURRENT_PROCESS_ID, Session, header, readable_buffer, static_buffer, writable_buffer};
use super::{Handle, Result};

pub type Path<'a> = &'a [u16];

const PATH_EMPTY: u32 = 1;
const PATH_UTF16: u32 = 4;
const SD_CARD: u32 = 9;

fn describe(path: Path) -> [u32; 2] {
    [PATH_UTF16, size_of_val(path) as u32]
}

fn data(id: u32, path: Path) -> [u32; 2] {
    static_buffer(id, unsafe { core::slice::from_raw_parts(path.as_ptr().cast(), size_of_val(path)) })
}

pub struct SdCard {
    session: Session,
    archive: [u32; 2],
}

impl SdCard {
    pub fn connect() -> Result<Self> {
        let session = Session::open_service("fs:USER")?;
        session.call::<{ header(0x801, 0, 2) }, 2, 0>([CURRENT_PROCESS_ID, 0])?;
        let empty = [0];
        let [size, address] = static_buffer(0, &empty);
        let archive =
            session.call::<{ header(0x80C, 3, 2) }, 5, 2>([SD_CARD, PATH_EMPTY, 1, size, address])?;
        Ok(Self { session, archive })
    }

    pub fn open(&self, path: Path, access: Access) -> Result<OpenFile> {
        let ([low, high], [kind, size], [buffer, address]) = (self.archive, describe(path), data(0, path));
        let [_descriptor, file] = self.session.call::<{ header(0x802, 7, 2) }, 9, 2>([
            0,
            low,
            high,
            kind,
            size,
            access as u32,
            0,
            buffer,
            address,
        ])?;
        Ok(OpenFile(Session::from_handle(Handle(file))))
    }

    pub fn open_directory(&self, path: Path) -> Result<OpenDirectory> {
        let ([low, high], [kind, size], [buffer, address]) = (self.archive, describe(path), data(0, path));
        let [_descriptor, directory] =
            self.session.call::<{ header(0x80B, 4, 2) }, 6, 2>([low, high, kind, size, buffer, address])?;
        Ok(OpenDirectory(Session::from_handle(Handle(directory))))
    }

    pub fn create_directory(&self, path: Path) -> Result<()> {
        let ([low, high], [kind, size], [buffer, address]) = (self.archive, describe(path), data(0, path));
        self.session
            .call::<{ header(0x809, 6, 2) }, 8, 0>([0, low, high, kind, size, 0, buffer, address])
            .map(drop)
    }

    pub fn delete_file(&self, path: Path) -> Result<()> {
        self.delete::<{ header(0x804, 5, 2) }>(path)
    }

    pub fn delete_directory(&self, path: Path) -> Result<()> {
        self.delete::<{ header(0x806, 5, 2) }>(path)
    }

    fn delete<const HEADER: u32>(&self, path: Path) -> Result<()> {
        let ([low, high], [kind, size], [buffer, address]) = (self.archive, describe(path), data(0, path));
        self.session.call::<HEADER, 7, 0>([0, low, high, kind, size, buffer, address]).map(drop)
    }

    pub fn rename_file(&self, from: Path, to: Path) -> Result<()> {
        let [low, high] = self.archive;
        let ([from_kind, from_size], [to_kind, to_size]) = (describe(from), describe(to));
        let ([from_buffer, from_address], [to_buffer, to_address]) = (data(1, from), data(2, to));
        #[rustfmt::skip]
        let parameters = [
            0,
            low, high, from_kind, from_size,
            low, high, to_kind, to_size,
            from_buffer, from_address, to_buffer, to_address,
        ];
        self.session.call::<{ header(0x805, 9, 4) }, 13, 0>(parameters).map(drop)
    }
}

#[derive(Clone, Copy)]
#[repr(u32)]
pub enum Access {
    Read = 0b001,
    Write = 0b111,
}

pub struct OpenFile(Session);

impl OpenFile {
    pub fn read(&self, offset: u32, buffer: &mut [u8]) -> Result<usize> {
        let size = buffer.len() as u32;
        let [descriptor, address] = writable_buffer(buffer);
        let [count] = self.0.call::<{ header(0x802, 3, 2) }, 5, 1>([offset, 0, size, descriptor, address])?;
        Ok(count as usize)
    }

    pub fn write(&self, offset: u32, data: &[u8]) -> Result<usize> {
        const NO_FLUSH: u32 = 0;
        let [descriptor, address] = readable_buffer(data);
        let [count] = self.0.call::<{ header(0x803, 4, 2) }, 6, 1>([
            offset,
            0,
            data.len() as u32,
            NO_FLUSH,
            descriptor,
            address,
        ])?;
        Ok(count as usize)
    }

    pub fn size(&self) -> Result<u32> {
        let [low, _high] = self.0.call::<{ header(0x804, 0, 0) }, 0, 2>([])?;
        Ok(low)
    }

    pub fn set_size(&self, size: u32) -> Result<()> {
        self.0.call::<{ header(0x805, 2, 0) }, 2, 0>([size, 0]).map(drop)
    }
}

impl Drop for OpenFile {
    fn drop(&mut self) {
        let _ = self.0.call::<{ header(0x808, 0, 0) }, 0, 0>([]);
    }
}

pub struct OpenDirectory(Session);

#[derive(Clone, Copy)]
#[repr(C)]
pub struct RawEntry {
    pub name: [u16; 0x106],
    short_name: [u8; 0x0E],
    flags: [u8; 2],
    pub attributes: u32,
    pub size: [u32; 2],
}

const _: () = assert!(size_of::<RawEntry>() == 0x228);

impl RawEntry {
    pub const EMPTY: Self =
        Self { name: [0; 0x106], short_name: [0; 0x0E], flags: [0; 2], attributes: 0, size: [0; 2] };

    pub fn is_directory(&self) -> bool {
        self.attributes & 1 != 0
    }
}

impl OpenDirectory {
    pub fn read(&self, entries: &mut [RawEntry]) -> Result<usize> {
        let count = entries.len() as u32;
        let bytes = unsafe {
            core::slice::from_raw_parts_mut(entries.as_mut_ptr().cast::<u8>(), size_of_val(entries))
        };
        let [descriptor, address] = writable_buffer(bytes);
        let [read] = self.0.call::<{ header(0x801, 1, 2) }, 3, 1>([count, descriptor, address])?;
        Ok(read as usize)
    }
}

impl Drop for OpenDirectory {
    fn drop(&mut self) {
        let _ = self.0.call::<{ header(0x802, 0, 0) }, 0, 0>([]);
    }
}
