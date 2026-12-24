use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::controller::Key;
use crate::file::File;
use crate::heap;
use crate::process::is_mapped;
use crate::sync::Local;
use crate::tools::viewer::{self, View};
use crate::ui::{Keyboard, List, MessageBox, Stage, draw_frame, is_closing, theme};

const FILE: &str = "Symbols.txt";

#[derive(Default)]
struct Names {
    text: String,
    entries: Vec<Entry>,
    is_cut: bool,
}

#[derive(Clone, Copy)]
struct Entry {
    address: u32,
    start: u32,
}

static NAMES: Local<Option<Names>> = Local::new(None);

fn with<R>(access: impl FnOnce(&mut Names) -> R) -> R {
    NAMES.with(|names| {
        access(names.get_or_insert_with(|| {
            let file = File::open(FILE);
            let limits = [256, 128, 64, 32, 16].map(|size| size * 1024);
            let limit = limits.into_iter().find(|limit| heap::has_room(limit + heap::SPARE)).unwrap_or(0);
            Names::load(limit, |take| file.iter().for_each(|file| file.for_each_line(&mut *take)))
        }))
    })
}

pub fn open_stage() -> Option<Stage> {
    let stage = Stage::open()?;
    with(|_| ());
    Some(stage)
}

impl Names {
    fn load(limit: usize, read: impl Fn(&mut dyn FnMut(&str) -> bool)) -> Self {
        const EXTRA: usize = 64;
        let (mut count, mut length, mut is_cut) = (0, 0, false);
        read(&mut |line| {
            if let Some((_, name)) = parse_line(line) {
                is_cut = (count + 1) * size_of::<Entry>() + length + name.len() + 1 > limit;
                if !is_cut {
                    (count, length) = (count + 1, length + name.len() + 1);
                }
            }
            !is_cut
        });
        let text = String::with_capacity(length + EXTRA * 32);
        let mut names = Self { text, entries: Vec::with_capacity(count + EXTRA), is_cut };
        read(&mut |line| {
            if let Some((address, name)) = parse_line(line).filter(|_| names.entries.len() < count) {
                names.push(address, name);
            }
            names.entries.len() < count
        });
        names.sort();
        names
    }

    fn push(&mut self, address: u32, name: &str) {
        self.entries.push(Entry { address, start: self.text.len() as u32 });
        self.text.push_str(name);
        self.text.push('\n');
    }

    fn sort(&mut self) {
        self.entries.sort_unstable_by_key(|entry| (entry.address, entry.start));
    }

    fn insert(&mut self, address: u32, name: &str) -> bool {
        let is_full = self.entries.len() == self.entries.capacity()
            || self.text.len() + name.len() + 1 > self.text.capacity();
        let size = self.text.len() + self.entries.len() * size_of::<Entry>();
        if is_full && !heap::has_room(size * 2 + heap::SPARE) {
            return false;
        }
        self.push(address, name);
        self.sort();
        true
    }

    fn name(&self, entry: Entry) -> &str {
        self.text[entry.start as usize..].split('\n').next().unwrap_or_default()
    }

    fn nearest(&self, address: u32) -> Option<Entry> {
        const REACH: u32 = 0x4000;
        let end = self.entries.partition_point(|entry| entry.address <= address);
        self.entries[..end].last().copied().filter(|entry| address - entry.address < REACH)
    }
}

fn parse_line(line: &str) -> Option<(u32, &str)> {
    let line = line.trim_start_matches('\u{FEFF}').trim();
    if line.starts_with('#') || line.starts_with("//") {
        return None;
    }
    let is_separator = |character: char| character.is_whitespace() || "=,;\"'".contains(character);
    let words = line.split(is_separator).map(|word| word.trim_matches(['<', '>', ':']));
    let mut address = None;
    let mut name = None;
    for word in words.filter(|word| !word.is_empty()) {
        match parse_address(word) {
            Some(value) => address = address.or(Some(value)),
            None if word.chars().count() > 1 => name = name.or(Some(word)),
            None => {}
        }
    }
    address.zip(name)
}

fn parse_address(word: &str) -> Option<u32> {
    let digits = word.strip_prefix("0x").or_else(|| word.strip_prefix("0X"));
    let digits = digits.or(Some(word).filter(|word| word.len() == 8))?;
    u32::from_str_radix(digits, 16).ok()
}

pub fn exact(address: u32) -> Option<String> {
    with(|names| {
        let entry = names.nearest(address).filter(|entry| entry.address == address)?;
        Some(names.name(entry).into())
    })
}

pub fn describe(address: u32) -> Option<String> {
    with(|names| {
        let entry = names.nearest(address)?;
        let name = names.name(entry);
        Some(match address - entry.address {
            0 => name.into(),
            offset => format!("{name}+0x{offset:X}"),
        })
    })
}

pub fn start_of(address: u32) -> Option<u32> {
    with(|names| names.nearest(address).map(|entry| entry.address))
}

pub fn edit(address: u32) {
    let keyboard = Keyboard::new(format!("{address:08X} の名前")).max_length(64);
    let old = exact(address).unwrap_or_default();
    let Some(name) = keyboard.initial(old).open_letters() else { return };
    let name: String = name.split_whitespace().collect::<Vec<_>>().join("_");
    if name.chars().count() < 2 {
        return MessageBox::show("名前は2文字以上にしてください。");
    }
    let is_added = with(|names| names.insert(address, &name));
    if !File::append(FILE, format!("{address:08X} {name}\n")) {
        MessageBox::show("SDカードに保存できませんでした。ゲームを終わると消えます。");
    } else if !is_added {
        MessageBox::show("メモリが足りないので、次に起動したときから出るようになります。");
    }
}

pub fn open() {
    let Some(mut stage) = Stage::open() else { return };
    let mut filter = String::new();
    let mut list = List::default();
    let mut shown: Vec<Entry> = with(|names| names.entries.clone());
    loop {
        let input = stage.show(|top, bottom| {
            let theme = theme();
            let title = if filter.is_empty() { "名前の一覧".into() } else { format!("「{filter}」を含む名前") };
            let area = draw_frame(top, &format!("{title}（{}）", shown.len()), &[]);
            with(|names| {
                list.draw(top, area, shown.len(), |top, index, row| {
                    const ADDRESS_WIDTH: usize = 60;
                    let entry = shown[index];
                    top.text(row.x, row.y, row.width, &format!("{:08X}", entry.address), theme.hint);
                    let width = row.width - ADDRESS_WIDTH;
                    top.text(row.x + ADDRESS_WIDTH, row.y, width, names.name(entry), theme.text);
                });
            });
            let buttons = [(Key::A, "見る"), (Key::X, "絞り込む"), (Key::Y, "名前を変える"), (Key::B, "戻る")];
            let area = draw_frame(bottom, "", &buttons);
            let is_cut = with(|names| names.is_cut);
            if shown.is_empty() || is_cut {
                let note = if is_cut {
                    "Symbols.txt がメモリに入りきらないので、途中までしか読んでいません。使わない名前を減らすか、\
                     大事なものを前に書いてください。"
                } else {
                    "プラグインのフォルダーに Symbols.txt を置くと、関数などの名前が出るようになります。\n\n\
                     00123450 Player_Update\n\nのように、アドレスと名前を1行に1つ書いてください。"
                };
                bottom.paragraph(area, note, theme.text);
            }
        });
        if stage.is_leaving(input) {
            return;
        }
        let selected = shown.get(list.selected).copied();
        if input.is(Key::X) {
            if let Some(text) = Keyboard::new("名前に含まれる文字").initial(filter.clone()).open_letters()
            {
                filter = text;
                let wanted = filter.to_lowercase();
                shown = with(|names| {
                    let is_wanted = |entry: &Entry| names.name(*entry).to_lowercase().contains(&wanted);
                    names.entries.iter().copied().filter(is_wanted).collect()
                });
                list = List::default();
            }
        } else if let Some(entry) = selected.filter(|_| input.is(Key::A)) {
            if is_mapped(entry.address, 4) {
                viewer::open(entry.address, View::guess(entry.address));
            } else {
                MessageBox::show("今は、このアドレスにメモリがありません。");
            }
        } else if let Some(entry) = selected.filter(|_| input.is(Key::Y)) {
            edit(entry.address);
        } else {
            list.handle(input.key, shown.len());
        }
        if is_closing() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(text: &str, limit: usize) -> Names {
        Names::load(limit, |take| _ = text.lines().all(take))
    }

    #[test]
    fn common_ways_of_writing_are_read() {
        let cases = [
            ("00123450 Player_Update", Some((0x0012_3450, "Player_Update"))),
            ("0x00123480 T Player_Draw", Some((0x0012_3480, "Player_Draw"))),
            ("001234A0 00000020 T _ZN6Player4JumpEv", Some((0x0012_34A0, "_ZN6Player4JumpEv"))),
            ("Player_Hit = 0x1234C0;", Some((0x0012_34C0, "Player_Hit"))),
            ("\"Player::Fall\",\"001234E0\",\"Function\"", Some((0x0012_34E0, "Player::Fall"))),
            ("001234F0 <Player_Land>:", Some((0x0012_34F0, "Player_Land"))),
            ("# 00123450 メモ", None),
            ("Player_Update", None),
            ("00123450", None),
            ("", None),
        ];
        for (line, expected) in cases {
            assert_eq!(parse_line(line), expected, "{line}");
        }
    }

    #[test]
    fn the_nearest_name_is_found() {
        let mut names = load("00200000 second\n00100000 first\n", 1000);
        let name = |names: &Names, address| {
            names.nearest(address).map(|entry| (names.name(entry).to_string(), address - entry.address))
        };
        assert_eq!(name(&names, 0x0010_0000), Some(("first".into(), 0)));
        assert_eq!(name(&names, 0x0010_0010), Some(("first".into(), 0x10)));
        assert_eq!(name(&names, 0x0010_4000), None, "離れすぎている");
        assert_eq!(name(&names, 0x000F_FFFF), None);
        assert!(names.insert(0x0010_0000, "renamed"));
        assert_eq!(name(&names, 0x0010_0000), Some(("renamed".into(), 0)));
    }

    #[test]
    fn a_long_list_is_cut_to_fit() {
        let text: String =
            (0..100).map(|index| format!("{:08X} name{index:04}\n", 0x0010_0000 + index)).collect();
        let names = load(&text, 170);
        assert!(names.is_cut);
        assert_eq!((names.entries.len(), names.name(names.entries[9])), (10, "name0009"));
        let names = load(&text, 1700);
        assert!(!names.is_cut && names.entries.len() == 100);
        assert!(load("", 0).entries.is_empty());
    }
}
