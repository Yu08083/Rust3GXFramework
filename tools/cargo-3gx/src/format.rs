use crate::bytes::{read_u32, slice};

pub const IMAGE_BASE: u32 = 0x0700_0100;
const PLUGIN_HEADER_SIZE: u32 = 0x100;
const PAGE: u32 = 0x1000;

const MAGIC_V2: &[u8; 8] = b"3GX$0002";
const MAGIC_V3: &[u8; 8] = b"3GX$0003";
const HEADER_SIZE: usize = 0x94;

const FLAG_HAS_LOAD_FUNCTION: u32 = 1 << 0;
const FLAG_HAS_SWAP_FUNCTIONS: u32 = 1 << 1;
const FLAG_SWAP_NOT_NEEDED: u32 = 1 << 7;

const CHECKSUM_CODE: [u32; 10] = [
    0xE892_1008,
    0xE150_0001,
    0x3490_2004,
    0x3023_3002,
    0x3003_039C,
    0x3023_3823,
    0x3AFF_FFF9,
    0xE1A0_0003,
    0xE12F_FF1E,
    NOP,
];
const NOP: u32 = 0xE320_F000;
const LOADER_FUNCTION_WORDS: usize = 32;
const CHECKSUM_SEED: u32 = 0x811C_9DC5;
const CHECKSUM_MULTIPLIER: u32 = 0x0100_0193;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Info {
    pub title: String,
    pub author: String,
    pub summary: String,
    pub description: String,
    pub targets: Vec<u32>,
    pub version: u32,
    pub flags: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Image {
    pub code: Vec<u8>,
    pub rodata: Vec<u8>,
    pub data: Vec<u8>,
    pub bss_size: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plugin {
    pub info: Info,
    pub image: Image,
}

impl Info {
    pub fn memory_size(&self) -> u32 {
        const MIB: u32 = 1024 * 1024;
        match (self.flags >> 2) & 3 {
            1 => 2 * MIB,
            2 => 10 * MIB,
            _ => 5 * MIB,
        }
    }

    pub fn swaps_to_sd(&self) -> bool {
        self.flags & FLAG_SWAP_NOT_NEEDED == 0
    }
}

impl Image {
    fn file_bytes(&self) -> Vec<u8> {
        [self.code.as_slice(), &self.rodata, &self.data].concat()
    }

    pub fn mapped_size(&self) -> u32 {
        let file_size = (self.code.len() + self.rodata.len() + self.data.len()) as u32;
        (PLUGIN_HEADER_SIZE + file_size + self.bss_size + PAGE) & !(PAGE - 1)
    }
}

impl Plugin {
    pub fn heap_size(&self) -> Option<u32> {
        self.info.memory_size().checked_sub(self.image.mapped_size())
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut file = vec![0; HEADER_SIZE];

        let author = append_text(&mut file, &self.info.author);
        let title = append_text(&mut file, &self.info.title);
        let summary = append_text(&mut file, &self.info.summary);
        let description = append_text(&mut file, &self.info.description);

        align(&mut file, 16);
        let targets = if self.info.targets.is_empty() { 0 } else { file.len() as u32 };
        append_words(&mut file, &self.info.targets);

        align(&mut file, 16);
        let checksum_function = file.len() as u32;
        let mut function = [NOP; LOADER_FUNCTION_WORDS];
        function[..CHECKSUM_CODE.len()].copy_from_slice(&CHECKSUM_CODE);
        append_words(&mut file, &function);

        align(&mut file, 16);
        let code = file.len() as u32;
        let rodata = code + self.image.code.len() as u32;
        let data = rodata + self.image.rodata.len() as u32;
        let image = self.image.file_bytes();
        file.extend_from_slice(&image);

        let flags = self.info.flags | FLAG_HAS_LOAD_FUNCTION | FLAG_HAS_SWAP_FUNCTIONS;
        let checksum_args = [CHECKSUM_SEED, CHECKSUM_MULTIPLIER, 0, 0];

        let mut header = Vec::with_capacity(HEADER_SIZE);
        header.extend_from_slice(MAGIC_V2);
        append_words(&mut header, &[self.info.version, 0]);
        append_words(&mut header, &[author.size, author.offset, title.size, title.offset]);
        append_words(&mut header, &[summary.size, summary.offset]);
        append_words(&mut header, &[description.size, description.offset]);
        append_words(&mut header, &[flags, checksum(&image)]);
        append_words(&mut header, &checksum_args);
        append_words(&mut header, &checksum_args);
        append_words(&mut header, &[code, rodata, data]);
        append_words(
            &mut header,
            &[
                self.image.code.len() as u32,
                self.image.rodata.len() as u32,
                self.image.data.len() as u32,
                self.image.bss_size,
            ],
        );
        append_words(&mut header, &[checksum_function; 3]);
        append_words(&mut header, &[self.info.targets.len() as u32, targets]);
        append_words(&mut header, &[0, 0, 0]);
        assert_eq!(header.len(), HEADER_SIZE);

        file[..HEADER_SIZE].copy_from_slice(&header);
        file
    }

    pub fn parse(file: &[u8]) -> Result<Self, String> {
        let magic = slice(file, 0, 8)?;
        if magic != MAGIC_V2 && magic != MAGIC_V3 {
            return Err("3GXファイルではありません".into());
        }
        let word = |offset| read_u32(file, offset);
        let text = |offset| read_text(file, word(offset + 4)?, word(offset)?);
        let block =
            |offset, size| slice(file, word(offset)? as usize, word(size)? as usize).map(<[u8]>::to_vec);

        let target_table = word(0x84)? as usize;
        let targets = (0..word(0x80)? as usize)
            .map(|index| read_u32(file, target_table + index * 4))
            .collect::<Result<_, _>>()?;

        let plugin = Self {
            info: Info {
                version: word(0x08)?,
                author: text(0x10)?,
                title: text(0x18)?,
                summary: text(0x20)?,
                description: text(0x28)?,
                flags: word(0x30)?,
                targets,
            },
            image: Image {
                code: block(0x58, 0x64)?,
                rodata: block(0x5C, 0x68)?,
                data: block(0x60, 0x6C)?,
                bss_size: word(0x70)?,
            },
        };
        Ok(plugin)
    }
}

fn checksum(image: &[u8]) -> u32 {
    let (words, rest) = image.as_chunks();
    assert!(rest.is_empty(), "イメージは4バイト単位");
    words.iter().fold(CHECKSUM_SEED, |hash, word| {
        let mixed = (hash ^ u32::from_le_bytes(*word)).wrapping_mul(CHECKSUM_MULTIPLIER);
        mixed ^ (mixed >> 16)
    })
}

pub fn title_id(low: u32) -> String {
    format!("00040000{low:08X}")
}

struct TextRef {
    offset: u32,
    size: u32,
}

fn append_text(file: &mut Vec<u8>, text: &str) -> TextRef {
    if text.is_empty() {
        return TextRef { offset: 0, size: 0 };
    }
    let offset = file.len() as u32;
    file.extend_from_slice(text.as_bytes());
    file.push(0);
    TextRef { offset, size: text.len() as u32 + 1 }
}

fn read_text(file: &[u8], offset: u32, size: u32) -> Result<String, String> {
    let raw = slice(file, offset as usize, size as usize)?;
    let raw = raw.strip_suffix(b"\0").unwrap_or(raw);
    Ok(String::from_utf8_lossy(raw).into_owned())
}

fn append_words(file: &mut Vec<u8>, words: &[u32]) {
    file.extend(words.iter().flat_map(|word| word.to_le_bytes()));
}

fn align(file: &mut Vec<u8>, alignment: usize) {
    file.resize(file.len().next_multiple_of(alignment), 0);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Plugin {
        Plugin {
            info: Info {
                title: "テスト".into(),
                author: "author".into(),
                summary: String::new(),
                description: "説明\n2行目".into(),
                targets: vec![0x0008_6200, 0x0008_6300],
                version: 0x0102_0300,
                flags: 1 << 2 | FLAG_SWAP_NOT_NEEDED,
            },
            image: Image {
                code: vec![0x11; 64],
                rodata: vec![0x22; 32],
                data: vec![0x33; 16],
                bss_size: 0x2345,
            },
        }
    }

    #[test]
    fn written_file_reads_back_the_same() {
        let plugin = sample();
        let read = Plugin::parse(&plugin.to_bytes()).unwrap();
        assert_eq!(read.image, plugin.image);
        assert_eq!(read.info.title, plugin.info.title);
        assert_eq!(read.info.description, plugin.info.description);
        assert_eq!(read.info.targets, plugin.info.targets);
        assert_eq!(read.info.version, plugin.info.version);
        assert_eq!(read.info.flags, plugin.info.flags | 0b11);
    }

    #[test]
    fn sections_are_contiguous_as_the_loader_requires() {
        let file = sample().to_bytes();
        let word = |offset| read_u32(&file, offset).unwrap();
        assert_eq!(word(0x5C), word(0x58) + word(0x64));
        assert_eq!(word(0x60), word(0x5C) + word(0x68));
        assert_eq!(file.len() as u32, word(0x60) + word(0x6C));
    }

    #[test]
    fn loader_function_is_nop_terminated_within_the_limit() {
        let file = sample().to_bytes();
        let offset = read_u32(&file, 0x74).unwrap() as usize;
        let words: Vec<u32> =
            (0..LOADER_FUNCTION_WORDS).map(|i| read_u32(&file, offset + i * 4).unwrap()).collect();
        assert!(words.contains(&NOP));
        assert_eq!(words[0], CHECKSUM_CODE[0]);
    }

    #[test]
    fn mapped_size_matches_the_loader_formula() {
        let image = Image { code: vec![0; 0xF00], bss_size: 0, ..Image::default() };
        assert_eq!(image.mapped_size(), 0x2000);
    }

    #[test]
    fn memory_size_follows_the_flags() {
        let size = |bits: u32| Info { flags: bits << 2, ..Info::default() }.memory_size() >> 20;
        assert_eq!([size(0), size(1), size(2)], [5, 2, 10]);
    }

    #[test]
    fn broken_files_are_rejected() {
        assert!(Plugin::parse(b"3GX$0001").is_err());
        let file = sample().to_bytes();
        assert!(Plugin::parse(&file[..file.len() - 1]).is_err());
    }
}
