mod scan;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use scan::{Found, NODE_SIZE, Scan};

use super::path::Path;
use super::progress::Progress;
use super::search::{self, Kind};
use super::viewer::{self, View};
use super::{references, regions, watchlist};
use crate::clock::DateTime;
use crate::controller::Key;
use crate::file::File;
use crate::gfx::Color;
use crate::heap;
use crate::ui::{Keyboard, List, MessageBox, Stage, draw_frame, is_closing, theme};

const FILE: &str = "Pointers.txt";

pub fn search(address: u32) {
    let saved = load();
    let options = ["新しく探す", "前の結果のうち、今ここを指すものだけを残す"];
    let choice =
        if saved.is_empty() { Some(0) } else { Keyboard::new("ポインター検索").choose(&options) };
    match choice {
        Some(0) => find(address),
        Some(_) => {
            let count = saved.len();
            let left: Vec<Path> = saved.into_iter().filter(|path| path.resolve() == Some(address)).collect();
            if left.is_empty() {
                return MessageBox::show(
                    "今ここを指すものは、1つもありませんでした。前の結果は残してあります。",
                );
            }
            save(&header(address), &left);
            MessageBox::show(format!("{count}個のうち、{}個が残りました。", left.len()));
            show(left);
        }
        None => {}
    }
}

fn find(address: u32) {
    let fixed = references::data_ranges();
    if fixed.iter().any(|range| range.contains(&address)) {
        return MessageBox::show("このアドレスは、ゲームを起動し直しても変わらないので、そのまま使えます。");
    }
    let depths = ["1回", "2回まで", "3回まで", "4回まで", "5回まで"];
    let Some(depth) = Keyboard::new("ポインターをたどる回数").choose_from(2, &depths) else {
        return;
    };
    let reaches = [0x100, 0x400, 0x1000, 0x4000];
    let names = reaches.map(|reach| format!("{reach:X}（{}バイト）まで", reach));
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let Some(reach) = Keyboard::new("ポインターの先からの距離").choose_from(1, &names) else {
        return;
    };

    let Some(mut stage) = Stage::open() else { return };
    let memory = regions::writable().into_iter().chain(fixed.iter().cloned()).filter_map(|range| {
        let words = |start: u32, size: u32| unsafe {
            core::slice::from_raw_parts(start as usize as *const u32, size as usize / 4)
        };
        let size = range.end - range.start;
        (size > 0).then(|| (range.start, words(range.start, size)))
    });
    let mut memory: Vec<(u32, &[u32])> = memory.collect();
    memory.sort_by_key(|(start, _)| *start);
    memory.dedup_by_key(|(start, _)| *start);
    let limits = [50_000, 25_000, 12_000, 6_000, 3_000, 1_000];
    let Some(limit) = limits.into_iter().find(|limit| heap::has_room(limit * NODE_SIZE + heap::SPARE)) else {
        return MessageBox::show("プラグインのメモリが足りません。");
    };
    let mut progress = Progress::new(&mut stage, "ポインターを探しています");
    let scan = Scan { memory, fixed: fixed.into(), reach: reaches[reach], depth: depth + 1, limit };
    let Found { paths, is_cut } = scan.run(address, |done, total| progress.update(done, total));
    if is_cut {
        MessageBox::show(
            "ポインターが多すぎるので、途中までしか調べていません。距離か回数を減らすと、全て調べられます。",
        );
    } else if paths.is_empty() && !progress.is_cancelled {
        MessageBox::show(
            "見つかりませんでした。たどる回数や、ポインターの先からの距離を増やしてみてください。",
        );
    }
    if !paths.is_empty() {
        save(&header(address), &paths);
        show(paths);
    }
}

fn load() -> Vec<Path> {
    File::read_text(FILE).unwrap_or_default().lines().filter_map(Path::parse).collect()
}

fn header(address: u32) -> String {
    format!("# {address:08X} へのポインター　{}", DateTime::now())
}

fn save(header: &str, paths: &[Path]) {
    let mut text = format!("{header}\n");
    paths.iter().for_each(|path| text += &format!("{path}\n"));
    if !File::write(FILE, text) {
        MessageBox::show("SDカードに書けなかったので、次に起動したときには使えません。");
    }
}

pub fn open() {
    let saved = load();
    if saved.is_empty() {
        return MessageBox::show(
            "まだ何も見つけていません。\n\nメモリビューアで値を選び、X の「ここへのポインターを探す」を選んでください。",
        );
    }
    show(saved);
}

fn show(mut paths: Vec<Path>) {
    let Some(mut stage) = Stage::open() else { return };
    let mut list = List::default();
    loop {
        let input = stage.show(|top, bottom| {
            let theme = theme();
            let area = draw_frame(top, &format!("ポインター（{}個）", paths.len()), &[]);
            list.draw(top, area, paths.len(), |top, index, row| {
                const PLACE: usize = 72;
                let path = &paths[index];
                top.text(row.x, row.y, row.width - PLACE, &format!("{path}"), theme.text);
                let (place, color) = path
                    .resolve()
                    .map_or(("（切れている）".into(), Color::Red), |place| (format!("→ {place:08X}"), theme.hint));
                top.text(row.x + row.width - PLACE, row.y, PLACE, &place, color);
            });
            let area = draw_frame(bottom, "", &[(Key::A, "見る"), (Key::X, "その他"), (Key::B, "戻る")]);
            let note = "ゲームを起動し直してから、目的の値をもう一度探し、X の「ここへのポインターを探す」で絞り込むと、\
                        確かなものだけが残ります。";
            bottom.paragraph(area, note, theme.text);
        });
        if stage.is_leaving(input) {
            return;
        }
        let selected = &paths[list.selected];
        if input.is(Key::A) {
            match selected.resolve() {
                Some(place) => viewer::open(place, View::Words),
                None => MessageBox::show("途中のポインターが、今は無効です。"),
            }
        } else if input.is(Key::X) {
            let options =
                ["見張りに加える", "今の値に固定するコードを作る", "Rust の書き方を見る", "一覧から消す"];
            match Keyboard::new(format!("{selected}")).choose(&options) {
                Some(0) => watchlist::add(Kind::U32, selected.clone()),
                Some(1) => search::freeze(Kind::U32, selected),
                Some(2) => MessageBox::show(selected.to_rust()),
                Some(3) => {
                    paths.remove(list.selected);
                    let text = File::read_text(FILE).unwrap_or_default();
                    save(text.lines().next().unwrap_or_default(), &paths);
                    if paths.is_empty() {
                        return;
                    }
                    list.fit(paths.len());
                }
                _ => {}
            }
        } else {
            list.handle(input.key, paths.len());
        }
        if is_closing() {
            return;
        }
    }
}

impl Path {
    fn to_rust(&self) -> String {
        let offsets: Vec<String> = self.offsets.iter().map(|offset| format!("0x{offset:X}")).collect();
        format!("Process::follow(0x{:08X}, &[{}])", self.base, offsets.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_become_rust() {
        let path = Path { base: 0x0080_0000, offsets: vec![0x10, 0x24] };
        assert_eq!(path.to_rust(), "Process::follow(0x00800000, &[0x10, 0x24])");
    }
}
