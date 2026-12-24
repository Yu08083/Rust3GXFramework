use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::controller::Key;
use crate::file::{Directory, File};
use crate::gfx::{Area, Canvas, Color, show_picture};
use crate::ui::{Input, List, MessageBox, Stage, TextView, draw_frame, is_closing, theme};

const FOLDER: &str = "Guide";

pub fn exists() -> bool {
    Directory::list(FOLDER).is_some()
}

pub fn open() {
    let Some(mut stage) = Stage::open() else { return };
    open_folder(&mut stage, FOLDER, "ガイド");
    show_picture(None);
}

struct Item {
    name: String,
    is_folder: bool,
}

fn open_folder(stage: &mut Stage, path: &str, title: &str) {
    let entries = Directory::list(path).unwrap_or_default();
    let mut items = Vec::new();
    let mut files = Vec::new();
    for entry in entries {
        let extension = |extension| strip_extension(&entry.name, extension);
        if entry.is_directory {
            items.push(Item { name: entry.name, is_folder: true });
        } else if let Some(name) = extension(".txt") {
            items.push(Item { name: name.into(), is_folder: false });
        } else if extension(".bmp").is_some() {
            files.push(format!("{path}/{}", entry.name));
        }
    }
    let mut pictures = Pictures { files, shown: None };
    pictures.show(0);
    let mut list = List::default();
    loop {
        let input = stage.show(|top, bottom| {
            let area = draw_frame(top, &format!("{title}{}", pictures.position()), &[]);
            list.draw(top, area, items.len(), |top, index, row| draw_item(top, &items[index], row));
            if items.is_empty() {
                top.paragraph(area, "ここには何もありません。", theme().hint);
            }
            pictures.draw(bottom, &[(Key::A, "開く"), (Key::B, "戻る")]);
        });
        if stage.is_leaving(input) {
            return;
        }
        if pictures.handle(input) {
            continue;
        }
        match items.get(list.selected) {
            Some(item) if input.is(Key::A) => {
                let path = format!("{path}/{}", item.name);
                if item.is_folder {
                    open_folder(stage, &path, &item.name);
                    pictures.show(pictures.shown.unwrap_or(0));
                } else {
                    open_text(stage, &format!("{path}.txt"), &item.name, &mut pictures);
                }
                if is_closing() {
                    return;
                }
            }
            _ => list.handle(input.key, items.len()),
        }
    }
}

fn open_text(stage: &mut Stage, path: &str, title: &str, pictures: &mut Pictures) {
    let Some(text) = File::read_text(path) else {
        return MessageBox::show("読めませんでした。ファイルが大きすぎるかもしれません。");
    };
    let mut view = TextView::new(&text);
    loop {
        let input = stage.show(|top, bottom| {
            let area = draw_frame(top, &format!("{title}{}", pictures.position()), &[]);
            view.draw(top, area);
            pictures.draw(bottom, &[(Key::B, "戻る")]);
        });
        if stage.is_leaving(input) {
            return;
        }
        if !pictures.handle(input) {
            view.handle(input.key);
        }
    }
}

fn draw_item(canvas: &mut Canvas, item: &Item, row: Area) {
    const ICON_WIDTH: usize = 18;
    if item.is_folder {
        canvas.fill(Area::new(row.x, row.y + 1, 5, 2), Color::Yellow);
        canvas.fill(Area::new(row.x, row.y + 3, 12, 8), Color::Yellow);
    } else {
        canvas.outline(Area::new(row.x + 1, row.y, 10, 12), theme().text);
        for line in 0..3 {
            canvas.fill(Area::new(row.x + 3, row.y + 3 + line * 2 + line, 6, 1), theme().text);
        }
    }
    canvas.text(row.x + ICON_WIDTH, row.y, row.width - ICON_WIDTH, &item.name, theme().text);
}

struct Pictures {
    files: Vec<String>,
    shown: Option<usize>,
}

impl Pictures {
    fn show(&mut self, index: usize) {
        let path = self.files.get(index).map(String::as_str);
        let is_shown = show_picture(path);
        self.shown = (is_shown && path.is_some()).then_some(index);
    }

    fn position(&self) -> String {
        match (self.shown, self.files.len()) {
            (Some(index), count @ 2..) => format!("（{} / {count}　L・R で画像を切り替え）", index + 1),
            _ => String::new(),
        }
    }

    fn draw(&self, bottom: &mut Canvas, buttons: &[(Key, &str)]) {
        if self.shown.is_some() {
            bottom.clear();
        } else {
            draw_frame(bottom, "", buttons);
        }
    }

    fn handle(&mut self, input: Input) -> bool {
        let (index, count) = (self.shown.unwrap_or(0), self.files.len());
        if count < 2 {
            return false;
        }
        let next = if input.is(Key::L) {
            index + count - 1
        } else if input.is(Key::R) {
            index + 1
        } else {
            return false;
        };
        self.show(next % count);
        true
    }
}

fn strip_extension<'a>(name: &'a str, extension: &str) -> Option<&'a str> {
    let (stem, end) = name.split_at_checked(name.len().checked_sub(extension.len())?)?;
    end.eq_ignore_ascii_case(extension).then_some(stem)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions_are_removed_in_any_case() {
        assert_eq!(strip_extension("マップ.TXT", ".txt"), Some("マップ"));
        assert_eq!(strip_extension("a.txt.bmp", ".txt"), None);
        assert_eq!(strip_extension("txt", ".txt"), None);
        assert_eq!(strip_extension("あ", ".txt"), None, "文字の途中では切らない");
        assert_eq!(strip_extension("ああ", ".txt"), None);
    }
}
