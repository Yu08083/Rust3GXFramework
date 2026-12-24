use crate::bytes::{read_u16, read_u32, slice};

const MACHINE_ARM: u16 = 40;
const SEGMENT_LOAD: u32 = 1;
const SECTION_NOBITS: u32 = 8;

pub struct Elf<'a> {
    bytes: &'a [u8],
    pub entry: u32,
    pub segments: Vec<Segment<'a>>,
}

pub struct Segment<'a> {
    pub address: u32,
    pub data: &'a [u8],
    pub memory_size: u32,
    pub executable: bool,
    pub writable: bool,
}

impl<'a> Elf<'a> {
    pub fn parse(bytes: &'a [u8]) -> Result<Self, String> {
        let ident = slice(bytes, 0, 16)?;
        if &ident[..4] != b"\x7fELF" {
            return Err("ELFファイルではありません".into());
        }
        let is_32bit_little_endian = ident[4] == 1 && ident[5] == 1;
        if !is_32bit_little_endian || read_u16(bytes, 18)? != MACHINE_ARM {
            return Err("32bit ARM の ELF ではありません".into());
        }

        let entry = read_u32(bytes, 24)?;
        let table = read_u32(bytes, 28)? as usize;
        let entry_size = read_u16(bytes, 42)? as usize;
        let count = read_u16(bytes, 44)? as usize;

        let mut segments = Vec::new();
        for index in 0..count {
            let header = table + index * entry_size;
            let memory_size = read_u32(bytes, header + 20)?;
            if read_u32(bytes, header)? != SEGMENT_LOAD || memory_size == 0 {
                continue;
            }
            let offset = read_u32(bytes, header + 4)? as usize;
            let file_size = read_u32(bytes, header + 16)? as usize;
            let flags = read_u32(bytes, header + 24)?;
            segments.push(Segment {
                address: read_u32(bytes, header + 8)?,
                data: slice(bytes, offset, file_size)?,
                memory_size,
                executable: flags & 1 != 0,
                writable: flags & 2 != 0,
            });
        }
        segments.sort_by_key(|segment| segment.address);
        Ok(Self { bytes, entry, segments })
    }

    pub fn section(&self, wanted: &str) -> Result<Option<&'a [u8]>, String> {
        let table = read_u32(self.bytes, 32)? as usize;
        let entry_size = read_u16(self.bytes, 46)? as usize;
        let count = read_u16(self.bytes, 48)? as usize;
        let names_index = read_u16(self.bytes, 50)? as usize;
        let names_offset = read_u32(self.bytes, table + names_index * entry_size + 16)? as usize;

        for index in 0..count {
            let header = table + index * entry_size;
            let name_start = names_offset + read_u32(self.bytes, header)? as usize;
            if read_c_str(self.bytes, name_start)? != wanted.as_bytes() {
                continue;
            }
            if read_u32(self.bytes, header + 4)? == SECTION_NOBITS {
                return Ok(None);
            }
            let offset = read_u32(self.bytes, header + 16)? as usize;
            let size = read_u32(self.bytes, header + 20)? as usize;
            return slice(self.bytes, offset, size).map(Some);
        }
        Ok(None)
    }

    pub fn read_memory(&self, address: u32, size: usize) -> Result<&'a [u8], String> {
        for segment in &self.segments {
            let Some(offset) = address.checked_sub(segment.address) else {
                continue;
            };
            if let Ok(found) = slice(segment.data, offset as usize, size) {
                return Ok(found);
            }
        }
        Err(format!("アドレス 0x{address:08X} のデータがELFにありません"))
    }
}

fn read_c_str(bytes: &[u8], start: usize) -> Result<&[u8], String> {
    let rest = bytes.get(start..).ok_or("ELFが途中で切れています")?;
    let end = rest.iter().position(|&byte| byte == 0).ok_or("ELFの文字列が閉じていません")?;
    Ok(&rest[..end])
}
