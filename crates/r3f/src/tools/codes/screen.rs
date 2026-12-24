use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::machine::Line;
use super::text::{self, Section};
use super::{CODES, Code, FILE};
use crate::controller::Key;
use crate::gfx::{Area, Canvas, Color};
use crate::ui::{Keyboard, List, MessageBox, Stage, draw_check_box, draw_frame, is_closing, theme};

pub fn open() {
    let unreadable = CODES.with(|codes| {
        codes.load();
        codes.path.clone().filter(|_| codes.is_unreadable)
    });
    if let Some(path) = unreadable {
        return MessageBox::show(format!(
            "{path} が大きすぎて、メモリに入りません。使わないコードを減らしてください。"
        ));
    }
    let Some(mut stage) = Stage::open() else { return };
    let mut list = SELECTED.with(|list| *list);
    loop {
        let count = CODES.with(|codes| codes.end());
        list.fit(count);
        let input = stage.show(|top, bottom| draw(top, bottom, &list, count));
        SELECTED.with(|selected| *selected = list);
        if stage.is_leaving(input) {
            return;
        }
        let selected = (count > 0).then_some(list.selected);
        if input.is(Key::Y) {
            create();
        } else if let Some(index) = selected.filter(|_| input.is(Key::A)) {
            CODES.with(|codes| {
                let code = &mut codes.list[index];
                code.set_enabled(!code.is_enabled);
                codes.count();
            });
        } else if let Some(index) = selected.filter(|_| input.is(Key::X)) {
            change(index);
            if is_closing() {
                return;
            }
        } else {
            list.handle(input.key, count);
        }
    }
}

static SELECTED: crate::sync::Local<List> = crate::sync::Local::new(List::START);

const ICON_WIDTH: usize = 18;

fn draw(top: &mut Canvas, bottom: &mut Canvas, list: &List, count: usize) {
    let theme = theme();
    CODES.with(|codes| {
        let area = draw_frame(top, "チートコード", &[]);
        list.draw(top, area, count, |top, index, row| {
            let code = &codes.list[index];
            if !code.is_heading() {
                draw_check_box(top, row, code.is_enabled);
            }
            let color = if code.error.is_some() { Color::Red } else { theme.text };
            let left = if code.is_heading() { 0 } else { ICON_WIDTH };
            top.text(row.x + left, row.y, row.width - left, &code.section.name, color);
        });

        let Some(code) = codes.list.get(list.selected).filter(|_| count > 0) else {
            let area = draw_frame(bottom, "", &[(Key::Y, "新しく作る"), (Key::B, "戻る")]);
            let note = format!(
                "コードはまだありません。\n\n\
                 {FILE} をプラグインと同じフォルダーに置くと、ここに並びます。/luma/titles や /cheats に\
                 置いてあるコードも、そのまま使えます。"
            );
            return bottom.paragraph(area, &note, theme.text);
        };
        let buttons = [(Key::A, "ON/OFF"), (Key::X, "直す"), (Key::Y, "新しく作る"), (Key::B, "戻る")];
        let area = draw_frame(bottom, &code.section.name, &buttons);
        match code.error_text() {
            Some(error) => bottom.paragraph(area, &error, Color::Red),
            None if code.section.note.is_empty() => {
                let lines: Vec<String> = code.section.lines.iter().take(8).map(describe).collect();
                bottom.lines(area, lines.iter().map(String::as_str), theme.hint);
            }
            None => bottom.paragraph(area, &code.section.note, theme.text),
        }
    });
}

fn describe([first, second]: &Line) -> String {
    format!("{first:08X} {second:08X}")
}

fn create() {
    let Some(name) = Keyboard::new("新しいコードの名前").open_text().filter(|name| !name.is_empty())
    else {
        return;
    };
    let mut lines = Vec::new();
    edit_lines(&name, &mut lines);
    if !lines.is_empty() {
        CODES.with(|codes| {
            let end = codes.end();
            codes.list.insert(end, Code::new(Section { name, lines, ..Section::default() }));
        });
        save();
    }
}

fn change(index: usize) {
    let section = |index: usize| CODES.with(|codes| codes.list[index].section.clone());
    let mut section = section(index);
    let options = ["コードを直す", "名前を変える", "説明を変える", "1つ上へ動かす", "1つ下へ動かす", "消す"];
    let Some(choice) = Keyboard::new(section.name.clone()).choose(&options) else { return };
    match choice {
        0 => {
            edit_lines(&section.name.clone(), &mut section.lines);
            replace(index, section);
        }
        1 => {
            let name = Keyboard::new("コードの名前").initial(&section.name).open_text();
            if let Some(name) = name.filter(|name| !name.is_empty()) {
                replace(index, Section { name, ..section });
            }
        }
        2 => {
            let note = Keyboard::new("説明").max_length(200).initial(&section.note).open_text();
            if let Some(note) = note {
                replace(index, Section { note, ..section });
            }
        }
        3 | 4 => {
            let other = if choice == 3 { index.checked_sub(1) } else { Some(index + 1) };
            CODES.with(|codes| {
                if let Some(other) = other.filter(|other| *other < codes.end()) {
                    codes.list.swap(index, other);
                    SELECTED.with(|list| list.select(other));
                }
            });
            save();
        }
        _ => {
            if MessageBox::yes_no(format!("「{}」を消しますか？", section.name)) {
                CODES.with(|codes| {
                    codes.list[index].set_enabled(false);
                    codes.list.remove(index);
                    codes.count();
                });
                save();
            }
        }
    }
}

fn replace(index: usize, section: Section) {
    let is_changed = CODES.with(|codes| {
        let old = &mut codes.list[index];
        if old.section == section {
            return false;
        }
        let is_enabled = old.is_enabled;
        old.set_enabled(false);
        *old = Code::new(section);
        old.set_enabled(is_enabled);
        codes.count();
        true
    });
    if is_changed {
        save();
    }
}

fn save() {
    if !CODES.with(|codes| codes.save()) {
        MessageBox::show("SDカードに保存できませんでした。");
    }
}

fn edit_lines(name: &str, lines: &mut Vec<Line>) {
    let Some(mut stage) = Stage::open() else { return };
    let mut list = List::default();
    loop {
        let count = lines.len() + 1;
        list.fit(count);
        let input = stage.show(|top, bottom| {
            let theme = theme();
            let area = draw_frame(top, name, &[]);
            list.draw(top, area, count, |top, index, row| {
                const NUMBER_WIDTH: usize = 36;
                top.text(row.x, row.y, NUMBER_WIDTH, &format!("{:>4}", index + 1), theme.hint);
                let content = Area { x: row.x + NUMBER_WIDTH, width: row.width - NUMBER_WIDTH, ..row };
                match lines.get(index) {
                    Some(line) => top.text(content.x, content.y, content.width, &describe(line), theme.text),
                    None => top.text(content.x, content.y, content.width, "（ここに加える）", theme.hint),
                }
            });
            let buttons = [(Key::A, "打ち込む"), (Key::X, "上に加える"), (Key::Y, "消す"), (Key::B, "戻る")];
            draw_frame(bottom, "", &buttons);
        });
        if stage.is_leaving(input) {
            return;
        }
        let index = list.selected;
        if input.is(Key::A) {
            let old = lines.get(index).map(describe).unwrap_or_default();
            if let Some(line) = type_line(&old) {
                if index < lines.len() {
                    lines[index] = line;
                } else {
                    lines.push(line);
                }
                list.select(index + 1);
            }
        } else if input.is(Key::X) {
            if let Some(line) = type_line("") {
                lines.insert(index, line);
            }
        } else if input.is(Key::Y) {
            if index < lines.len() {
                lines.remove(index);
            }
        } else {
            list.handle(input.key, count);
        }
    }
}

fn type_line(old: &str) -> Option<Line> {
    let digits = old.replace(' ', "");
    Keyboard::new("コード").max_length(16).initial(digits).open_digits("16桁の16進数", |digits| {
        let (first, second) = digits.split_at_checked(8)?;
        text::parse_line(&format!("{first} {second}"))
    })
}
