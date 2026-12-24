use alloc::format;

use super::{MenuEntry, Text};
use crate::controller::{Controller, Key};
use crate::gfx::{Area, LINE_HEIGHT};
use crate::ui::{List, Stage, draw_frame, theme};

pub(super) struct Hotkey {
    pub name: Text,
    pub keys: Key,
    pub default: Key,
}

pub(super) fn edit(entry: &mut MenuEntry) {
    let Some(mut stage) = Stage::open() else { return };
    let mut list = List::default();
    loop {
        let offset = usize::from(entry.has_settings());
        let count = entry.hotkeys.len() + offset;
        let input = stage.show(|top, bottom| {
            let theme = theme();
            let area = draw_frame(top, &entry.name, &[]);
            list.draw(top, area, count, |top, index, row| match index.checked_sub(offset) {
                None => top.text(row.x, row.y, row.width, "設定", theme.text),
                Some(index) => {
                    let hotkey = &entry.hotkeys[index];
                    let name = Area { width: row.width / 2, ..row };
                    top.text(name.x, name.y, name.width - 6, &hotkey.name, theme.text);
                    top.text(
                        name.right(),
                        row.y,
                        row.width - name.width,
                        &format!("{}", hotkey.keys),
                        theme.text,
                    );
                }
            });
            let buttons = [(Key::A, "変える"), (Key::Y, "最初に戻す"), (Key::B, "戻る")];
            draw_frame(bottom, "", &buttons);
        });
        if stage.is_leaving(input) {
            return;
        }
        match list.selected.checked_sub(offset) {
            None if input.is(Key::A) => entry.call_settings(),
            Some(index) if input.is(Key::A) => {
                let hotkey = &mut entry.hotkeys[index];
                if let Some(keys) = capture(&mut stage, &hotkey.name) {
                    hotkey.keys = keys;
                }
            }
            Some(index) if input.is(Key::Y) => entry.hotkeys[index].keys = entry.hotkeys[index].default,
            _ => list.handle(input.key, count),
        }
    }
}

pub(crate) fn capture(stage: &mut Stage, name: &str) -> Option<Key> {
    Controller::use_everything();
    let (mut keys, mut shown) = (Key::NONE, None);
    let mut is_ready = false;
    loop {
        if shown.replace(keys) != Some(keys) {
            stage.draw(|top, bottom| {
                let theme = theme();
                let area = draw_frame(top, name, &[]);
                top.paragraph(
                    area,
                    "使いたいボタンを、同時に押してください。\n離すと決まります。",
                    theme.text,
                );
                let y = area.y + LINE_HEIGHT * 5;
                top.text(area.x, y, area.width, &format!("{keys}"), theme.text);
                let area = draw_frame(bottom, "", &[]);
                bottom.paragraph(area, "画面に触れると、変えずに戻ります。", theme.text);
            });
        }
        stage.poll();
        let held = Controller::keys_down().without_circle_pad();
        if held.contains(Key::Touchpad) {
            return None;
        }
        if !is_ready {
            is_ready = held == Key::NONE;
        } else if held == Key::NONE && keys != Key::NONE {
            return Some(keys);
        } else {
            keys = keys | held;
        }
    }
}
