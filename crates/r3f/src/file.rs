use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::plugin::PluginHeader;
use crate::process::Process;
use crate::running;
use crate::sync::Local;
use crate::sys::Result;
use crate::sys::fs::{Access, OpenFile, RawEntry, SdCard};
use crate::sys::loader::Loader;

pub struct File(OpenFile);

impl File {
    pub fn read(path: &str) -> Option<Vec<u8>> {
        let file = Self::open(path)?;
        let size = file.size() as usize;
        let mut content = Vec::new();
        content.try_reserve_exact(size).ok()?;
        content.resize(size, 0);
        let count = file.read_at(0, &mut content)?;
        content.truncate(count);
        Some(content)
    }

    pub fn read_text(path: &str) -> Option<String> {
        const BYTE_ORDER_MARK: char = '\u{FEFF}';
        let mut text = match String::from_utf8(Self::read(path)?) {
            Ok(text) => text,
            Err(error) => String::from_utf8_lossy(error.as_bytes()).into_owned(),
        };
        if text.starts_with(BYTE_ORDER_MARK) {
            text.remove(0);
        }
        Some(text)
    }

    pub fn write(path: &str, content: impl AsRef<[u8]>) -> bool {
        Self::create(path).is_some_and(|file| file.write_at(0, content.as_ref()))
    }

    pub(crate) fn replace(path: &str, content: impl AsRef<[u8]>) -> bool {
        let new = format!("{path}.new");
        Self::write(&new, content) && {
            let _ = with_sd(|sd| sd.delete_file(&encode(&resolve(path))));
            Self::rename(&new, path)
        }
    }

    pub fn append(path: &str, content: impl AsRef<[u8]>) -> bool {
        Self::open_for_writing(path).is_some_and(|file| file.write_at(file.size(), content.as_ref()))
    }

    pub fn exists(path: &str) -> bool {
        Self::open(path).is_some()
    }

    pub fn remove(path: &str) -> bool {
        let result = with_sd(|sd| sd.delete_file(&encode(&resolve(path))));
        check("ファイルを消せません", path, result).is_some()
    }

    pub fn rename(from: &str, to: &str) -> bool {
        let result = with_sd(|sd| sd.rename_file(&encode(&resolve(from)), &encode(&resolve(to))));
        check("名前を変えられません", from, result).is_some()
    }

    pub fn open(path: &str) -> Option<Self> {
        let open = |path: String| with_sd(|sd| sd.open(&encode(&path), Access::Read)).ok();
        candidates(path).find_map(open).map(Self)
    }

    pub fn create(path: &str) -> Option<Self> {
        let file = Self::open_for_writing(path)?;
        check(CANNOT_WRITE, path, file.0.set_size(0)).map(|()| file)
    }

    fn open_for_writing(path: &str) -> Option<Self> {
        let target = resolve(path);
        let open = || with_sd(|sd| sd.open(&encode(&target), Access::Write));
        let result = open().or_else(|error| match target.rsplit_once('/') {
            Some((folder, _)) if !folder.is_empty() => {
                create_folders(folder).map_err(|_| error)?;
                open()
            }
            _ => Err(error),
        });
        check(CANNOT_WRITE, path, result).map(Self)
    }

    pub fn size(&self) -> u32 {
        self.0.size().unwrap_or(0)
    }

    pub fn read_at(&self, offset: u32, buffer: &mut [u8]) -> Option<usize> {
        if buffer.is_empty() { Some(0) } else { self.0.read(offset, buffer).ok() }
    }

    pub(crate) fn for_each_line(&self, take: impl FnMut(&str) -> bool) {
        for_each_line(vec![0; 4096], |offset, buffer| self.read_at(offset, buffer).unwrap_or(0), take);
    }

    pub fn write_at(&self, offset: u32, content: &[u8]) -> bool {
        content.is_empty() || self.0.write(offset, content).is_ok_and(|count| count == content.len())
    }
}

fn for_each_line(
    mut buffer: Vec<u8>,
    read: impl Fn(u32, &mut [u8]) -> usize,
    mut take: impl FnMut(&str) -> bool,
) {
    let (mut offset, mut kept) = (0, 0);
    loop {
        let count = read(offset, &mut buffer[kept..]);
        offset += count as u32;
        let filled = kept + count;
        let last_break = buffer[..filled].iter().rposition(|byte| *byte == b'\n');
        let end = if count == 0 { filled } else { last_break.map_or(0, |at| at + 1) };
        let complete = buffer[..end].strip_suffix(b"\n").unwrap_or(&buffer[..end]);
        let mut lines = complete.split(|byte| *byte == b'\n').map(String::from_utf8_lossy);
        if (end > 0 && !lines.all(|line| take(&line))) || count == 0 {
            return;
        }
        buffer.copy_within(end..filled, 0);
        kept = (filled - end) % buffer.len();
    }
}

pub struct Directory;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct DirectoryEntry {
    pub name: String,
    pub is_directory: bool,
    pub size: u32,
}

impl Directory {
    pub fn list(path: &str) -> Option<Vec<DirectoryEntry>> {
        let open = |path: String| with_sd(|sd| sd.open_directory(&encode(&path))).ok();
        let directory = candidates(path).find_map(open)?;
        let mut buffer = vec![RawEntry::EMPTY; 16];
        let mut entries = Vec::new();
        loop {
            match directory.read(&mut buffer).ok()? {
                0 => break,
                count => entries.extend(buffer.iter().take(count).map(DirectoryEntry::from_raw)),
            }
        }
        entries.sort_by(|a, b| (!a.is_directory, &a.name).cmp(&(!b.is_directory, &b.name)));
        Some(entries)
    }

    pub fn exists(path: &str) -> bool {
        with_sd(|sd| sd.open_directory(&encode(&resolve(path)))).is_ok()
    }

    pub fn create(path: &str) -> bool {
        check("フォルダーを作れません", path, create_folders(&resolve(path))).is_some()
    }

    pub fn remove(path: &str) -> bool {
        let result = with_sd(|sd| sd.delete_directory(&encode(&resolve(path))));
        check("フォルダーを消せません", path, result).is_some()
    }
}

impl DirectoryEntry {
    fn from_raw(raw: &RawEntry) -> Self {
        let name = raw.name.iter().copied().take_while(|unit| *unit != 0);
        let name = char::decode_utf16(name).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)).collect();
        Self { name, is_directory: raw.is_directory(), size: raw.size[0] }
    }
}

const CANNOT_WRITE: &str = "SDカードに書けません";

fn check<T>(what: &str, path: &str, result: Result<T>) -> Option<T> {
    if let Err(error) = &result {
        running::record(Err::<(), _>(format!("{what}：{path}（{error}）")));
    }
    result.ok()
}

fn create_folders(path: &str) -> Result<()> {
    let ends = path.match_indices('/').map(|(at, _)| at).skip(1).chain([path.len()]);
    for end in ends {
        let _ = with_sd(|sd| sd.create_directory(&encode(&path[..end])));
    }
    with_sd(|sd| sd.open_directory(&encode(path))).map(drop)
}

static SD: Local<Option<SdCard>> = Local::new(None);

fn with_sd<T>(access: impl FnOnce(&SdCard) -> Result<T>) -> Result<T> {
    SD.with(|sd| {
        if sd.is_none() {
            *sd = Some(SdCard::connect()?);
        }
        sd.as_ref().map(access).expect("connected just now")
    })
}

fn encode(path: &str) -> Vec<u16> {
    path.encode_utf16().chain([0]).collect()
}

struct Folders {
    own: String,
    shared: Option<String>,
}

static FOLDERS: Local<Option<Folders>> = Local::new(None);

impl Folders {
    fn locate() -> Self {
        let path = Loader::connect().and_then(|loader| loader.plugin_path()).unwrap_or_default();
        let folder = path.rsplit_once('/').map(|(folder, _)| String::from(folder));
        match folder {
            Some(own) if !PluginHeader::get().is_default() => Self { own, shared: None },
            shared => Self { own: format!("/luma/plugins/{:016X}", Process::title_id()), shared },
        }
    }
}

pub(crate) fn home() -> String {
    resolve("")
}

fn resolve(path: &str) -> String {
    FOLDERS.with(|folders| join(&folders.get_or_insert_with(Folders::locate).own, path))
}

fn candidates(path: &str) -> impl Iterator<Item = String> {
    let first = resolve(path);
    let second = FOLDERS.with(|folders| {
        let shared = folders.as_ref()?.shared.as_ref()?;
        Some(join(shared, path)).filter(|second| *second != first)
    });
    [Some(first), second].into_iter().flatten()
}

fn join(folder: &str, path: &str) -> String {
    match path.trim_end_matches('/') {
        "" if path.is_empty() => folder.into(),
        "" => "/".into(),
        path if path.starts_with('/') => path.into(),
        path => format!("{folder}/{path}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_start_from_the_folder_unless_they_begin_with_a_slash() {
        let paths = ["a.txt", "b/c.txt", "/d.txt", "/e/", "", "/"].map(|path| join("/plugin", path));
        assert_eq!(paths, ["/plugin/a.txt", "/plugin/b/c.txt", "/d.txt", "/e", "/plugin", "/"]);
    }

    #[test]
    fn files_are_split_into_lines_whatever_the_buffer_size() {
        let split = |text: &str, size: usize, limit: usize| {
            let mut lines = Vec::new();
            let read = |offset: u32, buffer: &mut [u8]| {
                let rest = &text.as_bytes()[offset as usize..];
                let count = rest.len().min(buffer.len());
                buffer[..count].copy_from_slice(&rest[..count]);
                count
            };
            for_each_line(vec![0; size], read, |line| {
                lines.push(String::from(line));
                lines.len() < limit
            });
            lines
        };
        for text in ["", "a", "a\n", "あいう\n\nbc\r\nd", "\n\n\n", "1234567890\nabc\n12\n"] {
            for size in 11..40 {
                assert_eq!(split(text, size, 100), text.split_terminator('\n').collect::<Vec<_>>(), "{size}");
            }
        }
        assert_eq!(split("a\nb\nc\n", 16, 2), ["a", "b"]);
        assert_eq!(split("ab\n1234567890\ncd\n", 8, 100).last().unwrap(), "cd");
    }

    #[test]
    fn names_are_utf16_with_a_terminator() {
        assert_eq!(encode("/あ"), [0x2F, 0x3042, 0]);
        let mut raw = RawEntry::EMPTY;
        raw.name[..3].copy_from_slice(&[0x3042, 0x61, 0xD800]);
        raw.attributes = 1;
        raw.size = [5, 0];
        let entry = DirectoryEntry { name: "あa\u{FFFD}".into(), is_directory: true, size: 5 };
        assert_eq!(DirectoryEntry::from_raw(&raw), entry);
    }
}
