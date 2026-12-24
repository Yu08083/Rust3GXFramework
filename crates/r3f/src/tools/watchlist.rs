use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::path::Path;
use super::search::{self, Kind, type_value};
use super::viewer::{self, View};
use crate::clock::DateTime;
use crate::controller::Key;
use crate::file::File;
use crate::gfx::Color;
use crate::osd::{OSD, Screen};
use crate::sync::Local;
use crate::ui::{Keyboard, List, MessageBox, Stage, draw_frame, is_closing, theme};

const FILE: &str = "Watch.txt";
const SHOWN: usize = 12;

struct Item {
    name: String,
    kind: Kind,
    place: Path,
    bits: Option<u64>,
    text: String,
    age: u32,
}

#[derive(Default)]
struct State {
    items: Vec<Item>,
    is_loaded: bool,
    is_shown: bool,
    log: Option<Log>,
}

static STATE: Local<State> =
    Local::new(State { items: Vec::new(), is_loaded: false, is_shown: false, log: None });

fn with<R>(access: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|state| {
        if !core::mem::replace(&mut state.is_loaded, true) {
            state.items = File::read_text(FILE).unwrap_or_default().lines().filter_map(Item::parse).collect();
        }
        access(state)
    })
}

impl Item {
    fn new(name: String, kind: Kind, place: Path) -> Self {
        Self { name, kind, place, bits: None, text: String::new(), age: u32::MAX }
    }

    fn parse(line: &str) -> Option<Self> {
        let mut parts = line.split('\t');
        let (name, kind, place) = (parts.next()?, parts.next()?, parts.next()?);
        let kind = Kind::ALL[Kind::CODES.iter().position(|code| *code == kind)?];
        Some(Self::new(name.into(), kind, Path::parse(place)?))
    }

    fn to_line(&self) -> String {
        format!("{}\t{}\t{}\n", self.name.replace(['\t', '\n'], " "), self.kind.code(), self.place)
    }

    fn read(&self) -> Option<u64> {
        self.kind.read(self.place.resolve()?)
    }

    fn value(&self) -> String {
        self.bits.map_or("－".into(), |bits| self.kind.format(bits, false))
    }

    fn update(&mut self) -> bool {
        let bits = self.read();
        let is_changed = bits != self.bits;
        self.age = self.age.saturating_add(1);
        if is_changed || self.text.is_empty() {
            self.age = if self.text.is_empty() { u32::MAX } else { 0 };
            self.bits = bits;
            self.text = format!("{} {}", self.name, self.value());
        }
        is_changed
    }
}

pub fn run() {
    const HIGHLIGHT: u32 = 20;
    STATE.with(|state| {
        if !state.is_shown && state.log.is_none() {
            return;
        }
        let is_changed = state.items.iter_mut().fold(false, |any, item| item.update() | any);
        if state.is_shown {
            for (index, item) in state.items.iter().take(SHOWN).enumerate() {
                let color = if item.age < HIGHLIGHT { Color::Yellow } else { Color::White };
                OSD::draw_text(Screen::Top, 4, 4 + index as u32 * 13, item.text.clone(), color);
            }
        }
        if let Some(log) = &mut state.log
            && !log.add(&state.items, is_changed)
        {
            state.log = None;
            OSD::notify_color("記録を書けないので、やめました", Color::Red);
        }
    });
}

struct Log {
    file: File,
    written: u32,
    waiting: String,
    frame: u32,
}

impl Log {
    fn start(items: &[Item]) -> Option<Self> {
        let time = DateTime::now().to_string().replace(':', "-");
        let file = File::create(&format!("Records/{time}.csv"))?;
        let mut waiting = String::from("\u{FEFF}フレーム");
        items.iter().for_each(|item| waiting += &format!(",{}", item.name.replace([',', '"', '\n'], " ")));
        waiting.push('\n');
        Some(Self { file, written: 0, waiting, frame: 0 })
    }

    fn add(&mut self, items: &[Item], is_changed: bool) -> bool {
        const LIMIT: usize = 4096;
        const INTERVAL: u32 = 120;
        if is_changed || self.frame == 0 {
            self.waiting += &format!("{}", self.frame);
            items.iter().for_each(|item| self.waiting += &format!(",{}", item.value()));
            self.waiting.push('\n');
        }
        self.frame += 1;
        let is_due = self.waiting.len() > LIMIT || self.frame.is_multiple_of(INTERVAL);
        !is_due || self.flush()
    }

    fn flush(&mut self) -> bool {
        let is_written = self.file.write_at(self.written, self.waiting.as_bytes());
        self.written += self.waiting.len() as u32;
        self.waiting.clear();
        is_written
    }
}

fn save() {
    let text: String = with(|state| state.items.iter().map(Item::to_line).collect());
    if !File::write(FILE, text) {
        MessageBox::show("SDカードに保存できませんでした。ゲームを終わると消えます。");
    }
}

pub fn add(kind: Kind, place: Path) {
    let name = Keyboard::new(format!("{place} の名前")).max_length(20).initial(&place);
    let Some(name) = name.open_text().filter(|name| !name.is_empty()) else { return };
    with(|state| {
        state.items.push(Item::new(name, kind, place));
        state.is_shown = true;
    });
    save();
}

pub fn open() {
    let Some(mut stage) = Stage::open() else { return };
    let mut list = List::default();
    loop {
        let (count, is_shown, is_logging) = with(|state| {
            state.items.iter_mut().for_each(|item| _ = item.update());
            (state.items.len(), state.is_shown, state.log.is_some())
        });
        list.fit(count);
        let input = stage.show(|top, bottom| {
            let theme = theme();
            let area = draw_frame(top, "見張り", &[]);
            with(|state| {
                list.draw(top, area, count, |top, index, row| {
                    const VALUE: usize = 130;
                    let item = &state.items[index];
                    top.text(row.x, row.y, VALUE - 6, &item.name, theme.text);
                    top.text(row.x + VALUE, row.y, 90, &item.value(), Color::Yellow);
                    let rest = VALUE + 96;
                    top.text(row.x + rest, row.y, row.width - rest, &format!("{}", item.place), theme.hint);
                });
            });
            let mut buttons = Vec::new();
            if count > 0 {
                let show = if is_shown { "画面に出さない" } else { "画面に出す" };
                let log = if is_logging { "記録を終える" } else { "記録する" };
                buttons.extend([(Key::A, "変える"), (Key::X, "その他"), (Key::Y, show), (Key::Start, log)]);
            }
            buttons.push((Key::B, "戻る"));
            let area = draw_frame(bottom, "", &buttons);
            let note = match (count, is_logging) {
                (0, _) => "まだ何もありません。\n\nメモリビューアや検索の結果で、X の「見張りに加える」を選んでください。",
                (_, true) => "値が変わるたびに、Records フォルダーの表に記録しています。",
                _ => "画面に出すと、ゲーム中に値の動きを見られます。記録すると、表計算ソフトで開ける表になります。",
            };
            bottom.paragraph(area, note, theme.text);
        });
        if stage.is_leaving(input) {
            return;
        }
        let selected = list.selected;
        if count > 0 && input.is(Key::A) {
            change(selected);
        } else if count > 0 && input.is(Key::X) {
            choose(selected);
        } else if count > 0 && input.is(Key::Y) {
            with(|state| state.is_shown = !state.is_shown);
        } else if count > 0 && input.is(Key::Start) {
            toggle_log();
        } else {
            list.handle(input.key, count);
        }
        if is_closing() {
            return;
        }
    }
}

fn toggle_log() {
    let is_ok = with(|state| match state.log.take() {
        Some(mut log) => log.flush(),
        None => {
            state.log = Log::start(&state.items);
            state.log.is_some()
        }
    });
    if !is_ok {
        MessageBox::show("SDカードに書けませんでした。");
    }
}

fn change(index: usize) {
    let (kind, bits, place) = with(|state| {
        let item = &state.items[index];
        (item.kind, item.bits, item.place.resolve())
    });
    let Some(place) = place else {
        return MessageBox::show("途中のポインターが、今は無効です。");
    };
    if let Some((value, _)) = type_value(kind, false, bits)
        && !kind.write(place, value)
    {
        MessageBox::show("書き込めませんでした。");
    }
}

fn choose(index: usize) {
    let (name, kind, place) = with(|state| {
        let item = &state.items[index];
        (item.name.clone(), item.kind, item.place.clone())
    });
    let options = [
        "メモリビューアで見る",
        "名前を変える",
        "種類を変える",
        "今の値に固定するコードを作る",
        "上へ動かす",
        "一覧から消す",
    ];
    match Keyboard::new(name.clone()).choose(&options) {
        Some(0) => match place.resolve() {
            Some(address) => return viewer::open(address, View::Bytes),
            None => return MessageBox::show("途中のポインターが、今は無効です。"),
        },
        Some(1) => {
            let typed = Keyboard::new("新しい名前").max_length(20).initial(name).open_text();
            let Some(name) = typed.filter(|name| !name.is_empty()) else { return };
            with(|state| state.items[index] = Item::new(name, kind, place));
        }
        Some(2) => {
            let current = Kind::ALL.iter().position(|other| *other == kind).unwrap_or(0);
            let Some(choice) = Keyboard::new("値の種類").choose_from(current, &Kind::NAMES) else {
                return;
            };
            with(|state| state.items[index] = Item::new(name, Kind::ALL[choice], place));
        }
        Some(3) => return search::freeze(kind, &place),
        Some(4) => with(|state| state.items.swap(index, index.saturating_sub(1))),
        Some(5) => with(|state| _ = state.items.remove(index)),
        _ => return,
    }
    with(|state| state.log = None);
    save();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_survive_a_round_trip() {
        let place = Path { base: 0x0080_0000, offsets: vec![0x10, 0x24] };
        let item = Item::new("体力\t1".into(), Kind::F32, place);
        let line = item.to_line();
        assert_eq!(line, "体力 1\tf32\t[[00800000]+10]+24\n");
        let read = Item::parse(line.trim_end()).unwrap();
        assert_eq!((read.name.as_str(), read.kind, read.place), ("体力 1", Kind::F32, item.place));
        for wrong in ["", "名前", "名前\tu33\t08000000", "名前\tu32\tzzz"] {
            assert!(Item::parse(wrong).is_none(), "{wrong}");
        }
    }
}
