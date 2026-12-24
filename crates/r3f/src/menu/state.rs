use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::{MenuFolder, MenuItem, PluginMenu, Text};
use crate::controller::{Controller, Key};
use crate::file::File;
use crate::settings::settings;

const FILE: &str = "R3F-settings.txt";

const ENABLED: &str = "[ON]";
const FAVORITES: &str = "[お気に入り]";
const HOTKEYS: &str = "[ボタン]";
const CODES: &str = "[コード]";
const SETTINGS: &str = "[設定]";
const OPEN_KEY: &str = "メニューを開くボタン";
const SCREENSHOT_KEY: &str = "スクリーンショットのボタン";
const REMEMBER: &str = "ONを覚える";
const CATCH_CRASHES: &str = "エラーで止める";

impl PluginMenu {
    pub(super) fn load(&mut self) {
        if let Some(text) = File::read_text(FILE) {
            Controller::update();
            let is_safe_start = Controller::is_key_down(settings(|settings| settings.open_key));
            self.apply(&text, !is_safe_start);
        }
        self.saved = self.describe();
    }

    pub(super) fn save(&mut self) {
        let text = self.describe();
        if text != self.saved && File::write(FILE, &text) {
            self.saved = text;
        }
    }

    fn apply(&mut self, text: &str, enables_cheats: bool) {
        settings(|settings| {
            for (name, value) in section(text, SETTINGS).filter_map(|line| line.rsplit_once('=')) {
                match name {
                    OPEN_KEY => settings.open_key = Key::parse(value).unwrap_or(settings.open_key),
                    SCREENSHOT_KEY => settings.screenshot_key = Key::parse(value),
                    REMEMBER => settings.remembers_cheats = true,
                    CATCH_CRASHES => settings.catches_crashes = true,
                    _ => {}
                }
            }
            if settings.remembers_cheats && enables_cheats {
                settings.enabled_codes = section(text, CODES).map(String::from).collect();
            }
        });
        let remembers_cheats = settings(|settings| settings.remembers_cheats);
        self.root.visit("", &mut |id, item| {
            *item.is_favorite() = section(text, FAVORITES).any(|line| line == id);
            let MenuItem::Entry(entry) = item else { return };
            if remembers_cheats && enables_cheats && section(text, ENABLED).any(|line| line == id) {
                entry.enable();
            }
            for hotkey in &mut entry.hotkeys {
                let prefix = format!("{id}/{}=", hotkey.name);
                let saved = section(text, HOTKEYS).find_map(|line| line.strip_prefix(prefix.as_str()));
                hotkey.keys = saved.and_then(Key::parse).unwrap_or(hotkey.keys);
            }
        });
    }

    fn describe(&mut self) -> String {
        let (mut enabled, mut favorites, mut hotkeys) = (Vec::new(), Vec::new(), Vec::new());
        self.root.visit("", &mut |id, item| {
            if *item.is_favorite() {
                favorites.push(String::from(id));
            }
            let MenuItem::Entry(entry) = item else { return };
            if entry.is_activated() {
                enabled.push(String::from(id));
            }
            let changed = entry.hotkeys.iter().filter(|hotkey| hotkey.keys != hotkey.default);
            hotkeys.extend(changed.map(|hotkey| format!("{id}/{}={}", hotkey.name, hotkey.keys)));
        });
        let (options, codes) = settings(|settings| {
            let mut options = Vec::new();
            if settings.open_key != settings.default_open_key {
                options.push(format!("{OPEN_KEY}={}", settings.open_key));
            }
            if let Some(keys) = settings.screenshot_key {
                options.push(format!("{SCREENSHOT_KEY}={keys}"));
            }
            if settings.catches_crashes {
                options.push(format!("{CATCH_CRASHES}=はい"));
            }
            if settings.remembers_cheats {
                options.push(format!("{REMEMBER}=はい"));
                return (options, settings.enabled_codes.clone());
            }
            enabled.clear();
            (options, Vec::new())
        });

        let mut text = String::new();
        let sections = [
            (SETTINGS, options),
            (ENABLED, enabled),
            (CODES, codes),
            (FAVORITES, favorites),
            (HOTKEYS, hotkeys),
        ];
        for (name, lines) in sections.iter().filter(|(_, lines)| !lines.is_empty()) {
            text.push_str(name);
            text.push('\n');
            for line in lines {
                text.push_str(line);
                text.push('\n');
            }
        }
        text
    }
}

fn section<'a>(text: &'a str, name: &'static str) -> impl Iterator<Item = &'a str> {
    let is_heading = |line: &&str| [ENABLED, FAVORITES, HOTKEYS, CODES, SETTINGS].contains(line);
    text.lines().skip_while(move |line| *line != name).skip(1).take_while(move |line| !is_heading(line))
}

impl MenuFolder {
    fn visit(&mut self, parent: &str, action: &mut impl FnMut(&str, &mut MenuItem)) {
        let mut names: Vec<Text> = Vec::new();
        for item in &mut self.items {
            let name = match item {
                MenuItem::Entry(entry) => entry.id_name.clone(),
                MenuItem::Folder(folder) => folder.name.clone(),
            };
            let mut id = format!("{parent}{}", name.replace('\n', " "));
            let same = names.iter().filter(|other| **other == name).count();
            if same > 0 {
                id.push_str(&format!("#{}", same + 1));
            }
            names.push(name);
            action(&id, item);
            if let MenuItem::Folder(folder) = item {
                folder.visit(&format!("{id}/"), action);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::MenuEntry;
    use crate::sync::test_alone;

    fn menu() -> PluginMenu {
        let mut menu = PluginMenu::new("");
        for _ in 0..2 {
            menu += MenuEntry::new("同じ名前", |_| {}).hotkey("押す", Key::L | Key::A);
        }
        let mut folder = MenuFolder::new("中");
        folder += MenuEntry::new("チート", |_| {});
        folder += MenuEntry::action("実行", |_| {});
        menu += folder;
        menu
    }

    fn reset() {
        settings(|settings| {
            (settings.open_key, settings.default_open_key) = (Key::Select, Key::Select);
            settings.screenshot_key = None;
            settings.remembers_cheats = false;
            settings.catches_crashes = false;
            settings.enabled_codes.clear();
        });
    }

    fn entry<'a>(menu: &'a mut PluginMenu, path: &[usize]) -> &'a mut MenuEntry {
        let MenuItem::Entry(entry) = menu.root.item(path) else { panic!() };
        entry
    }

    #[test]
    fn everything_is_written_and_read_back() {
        let _alone = test_alone();
        reset();
        let mut first = menu();
        assert_eq!(first.describe(), "", "何も変えていなければ、何も書かない");

        entry(&mut first, &[1]).enable();
        entry(&mut first, &[2, 0]).enable();
        entry(&mut first, &[1]).hotkeys[0].keys = Key::ZL | Key::DPadUp;
        *first.root.item(&[2]).is_favorite() = true;
        settings(|settings| {
            settings.open_key = Key::Start;
            settings.enabled_codes.push("無限".into());
        });
        let expected =
            "[設定]\nメニューを開くボタン=START\n[お気に入り]\n中\n[ボタン]\n同じ名前#2/押す=ZL+↑\n";
        assert_eq!(first.describe(), expected, "覚えないときは、ON を書かない");

        settings(|settings| settings.remembers_cheats = true);
        let text = first.describe();
        assert!(text.contains("[ON]\n同じ名前#2\n中/チート\n[コード]\n無限\n"), "{text}");

        reset();
        let mut second = menu();
        second.apply(&text, true);
        assert_eq!(second.describe(), text);
        assert!(!entry(&mut second, &[0]).is_activated());
        assert_eq!(entry(&mut second, &[0]).key(0), Key::L | Key::A);

        reset();
        let mut third = menu();
        third.apply(&text, false);
        assert!(!entry(&mut third, &[1]).is_activated(), "安全な起動では ON にしない");
        assert_eq!(entry(&mut third, &[1]).key(0), Key::ZL | Key::DPadUp);
        reset();
    }

    #[test]
    fn unknown_lines_are_ignored() {
        let _alone = test_alone();
        reset();
        let mut menu = menu();
        menu.apply(
            "ごみ\n[設定]\nメニューを開くボタン=?\n=\nONを覚える=はい\n[ON]\nもうない\n中/実行\n\n",
            true,
        );
        assert_eq!(menu.describe(), "[設定]\nONを覚える=はい\n");
        reset();
    }
}
