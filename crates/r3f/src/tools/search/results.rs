use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::scan::{Hit, LIMIT, Results};
use super::type_value;
use super::value::Kind;
use crate::controller::Key;
use crate::file::File;
use crate::gfx::{Area, Color};
use crate::tools::path::Path;
use crate::tools::viewer::{self, View};
use crate::tools::{codes, pointers, watchlist};
use crate::ui::{Keyboard, List, MessageBox, Stage, draw_frame, is_closing, theme};

#[derive(Default)]
pub struct ResultList {
    list: List,
}

const EXPORT_FILE: &str = "ExportedAddresses.txt";

impl ResultList {
    pub fn open(&mut self, results: &Results, is_hex: bool) {
        const JUMP: usize = 100;
        let Some(mut stage) = Stage::open() else { return };
        let count = results.hits.len();
        loop {
            let input = stage.show(|top, bottom| {
                let theme = theme();
                let shown =
                    if results.count > LIMIT { format!("（最初の{LIMIT}件）") } else { String::new() };
                let area = draw_frame(top, &format!("{}件{shown}", results.count), &[]);
                self.list.draw(top, area, count, |top, index, row| {
                    const ADDRESS_WIDTH: usize = 64;
                    let hit = &results.hits[index];
                    let old = results.kind.format(hit.value(), is_hex);
                    let now = results.kind.read(hit.address).map(|bits| results.kind.format(bits, is_hex));
                    top.text(row.x, row.y, row.width, &format!("{:08X}", hit.address), theme.hint);
                    let rest = Area { x: row.x + ADDRESS_WIDTH, width: row.width - ADDRESS_WIDTH, ..row };
                    match now {
                        Some(now) if now == old => top.text(rest.x, rest.y, rest.width, &now, theme.text),
                        Some(now) => {
                            top.text(rest.x, rest.y, rest.width, &format!("{now} ← {old}"), Color::Yellow)
                        }
                        None => top.text(rest.x, rest.y, rest.width, "（なくなりました）", Color::Red),
                    }
                });
                let buttons = [
                    (Key::A, "変える"),
                    (Key::X, "その他"),
                    (Key::L, "-100"),
                    (Key::R, "+100"),
                    (Key::B, "戻る"),
                ];
                draw_frame(bottom, "", &buttons);
            });
            if stage.is_leaving(input) {
                return;
            }
            let selected = self.list.selected;
            let hit = &results.hits[selected];
            if input.is(Key::A) {
                let now = results.kind.read(hit.address);
                if let Some((value, _)) = type_value(results.kind, is_hex, now)
                    && !results.kind.write(hit.address, value)
                {
                    MessageBox::show("書き込めませんでした。");
                }
            } else if input.is(Key::X) {
                use_hit(results, hit);
                if is_closing() {
                    return;
                }
            } else if input.is(Key::L) {
                self.list.select(selected.saturating_sub(JUMP));
            } else if input.is(Key::R) {
                self.list.select((selected + JUMP).min(count - 1));
            } else {
                self.list.handle(input.key, count);
            }
        }
    }
}

pub fn describe(results: &Results, hit: &Hit, is_hex: bool) -> String {
    format!("{:08X}: {}", hit.address, results.kind.format(hit.value(), is_hex))
}

fn use_hit(results: &Results, hit: &Hit) {
    let options = [
        "メモリビューアで見る",
        "今の値に固定するコードを作る",
        "見張りに加える",
        "ここへのポインターを探す",
        "このアドレスを書き出す",
        "全てのアドレスを書き出す",
    ];
    let place = Path::direct(hit.address);
    match Keyboard::new(format!("{:08X}", hit.address)).choose(&options) {
        Some(0) => viewer::open(hit.address, View::Bytes),
        Some(1) => create_code(results.kind, &place),
        Some(2) => watchlist::add(results.kind, place),
        Some(3) => pointers::search(hit.address),
        Some(4) => export(results, core::slice::from_ref(hit)),
        Some(5) => export(results, &results.hits),
        _ => {}
    }
}

pub fn create_code(kind: Kind, place: &Path) {
    let Some(value) = place.resolve().and_then(|address| kind.read(address)) else {
        return MessageBox::show("今の値を読めませんでした。");
    };
    let name = Keyboard::new("コードの名前").initial(place).open_text();
    let Some(name) = name.filter(|name| !name.is_empty()) else { return };
    let message = if codes::add(name, freeze(kind, place, value)) {
        "コードを作って ON にしました。\n「ツール」の「チートコード」で、いつでも切り替えられます。"
    } else {
        "コードを ON にしましたが、SDカードには保存できませんでした。"
    };
    MessageBox::show(message);
}

fn freeze(kind: Kind, place: &Path, value: u64) -> Vec<codes::Line> {
    const LIMIT: u32 = 0x1000_0000;
    const SET_OFFSET: u32 = 0xD300_0000;
    const END: codes::Line = [0xD200_0000, 0];
    const IF_NOT_EQUAL: u32 = 0x6000_0000;
    const LOAD_OFFSET: u32 = 0xB000_0000;

    let mut lines = Vec::new();
    let mut address = place.base;
    for offset in &place.offsets {
        if address >= LIMIT {
            lines.push([SET_OFFSET, address]);
            address = 0;
        }
        lines.extend([[IF_NOT_EQUAL | address, 0], [LOAD_OFFSET | address, 0]]);
        address = *offset;
    }
    if address >= LIMIT {
        lines.push([SET_OFFSET, address]);
        address = 0;
    }
    let is_simple = lines.is_empty();
    let (low, high) = (value as u32, (value >> 32) as u32);
    match kind.size() {
        1 => lines.push([0x2000_0000 | address, low]),
        2 => lines.push([0x1000_0000 | address, low]),
        4 => lines.push([address, low]),
        _ => lines.extend([[address, low], [address + 4, high]]),
    }
    lines.extend((!is_simple).then_some(END));
    lines
}

fn export(results: &Results, hits: &[Hit]) {
    let mut text = String::new();
    for hit in hits {
        text.push_str(&describe(results, hit, false));
        text.push('\n');
    }
    if File::append(EXPORT_FILE, text) {
        MessageBox::show(format!("{EXPORT_FILE} に{}件書き足しました。", hits.len()));
    } else {
        MessageBox::show("SDカードに書けませんでした。");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn freezing_codes_fit_the_size_and_the_address() {
        let freeze = |kind, address, value| super::freeze(kind, &Path::direct(address), value);
        assert_eq!(freeze(Kind::U8, 0x0800_0001, 7), [[0x2800_0001, 7]]);
        assert_eq!(freeze(Kind::U16, 0x0800_0002, 7), [[0x1800_0002, 7]]);
        assert_eq!(freeze(Kind::F32, 0x0800_0004, 7), [[0x0800_0004, 7]]);
        assert_eq!(freeze(Kind::U64, 0x0800_0008, 7 << 32 | 1), [[0x0800_0008, 1], [0x0800_000C, 7]]);
        let far = [[0xD300_0000, 0x3000_0004], [0x1000_0000, 7], [0xD200_0000, 0]];
        assert_eq!(freeze(Kind::U16, 0x3000_0004, 7), far);
    }

    #[test]
    fn freezing_codes_follow_pointers() {
        let place = Path { base: 0x0080_0000, offsets: vec![0x10, 0x24] };
        let expected = [
            [0x6080_0000, 0],
            [0xB080_0000, 0],
            [0x6000_0010, 0],
            [0xB000_0010, 0],
            [0x1000_0024, 999],
            [0xD200_0000, 0],
        ];
        assert_eq!(freeze(Kind::U16, &place, 999), expected);
    }
}
