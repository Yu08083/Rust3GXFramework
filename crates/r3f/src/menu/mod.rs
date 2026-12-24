mod entry;
pub(crate) mod hotkey;
mod state;

use alloc::borrow::Cow;
use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::ops::AddAssign;

pub use entry::MenuEntry;

use crate::controller::{Controller, Key};
use crate::gfx::{Area, Canvas, Color};
use crate::osd::OSD;
use crate::settings::settings;
use crate::ui::{List, Stage, Theme, draw_frame, is_closing, set_theme, theme};
use crate::{frame, tools};

type Text = Cow<'static, str>;

pub struct PluginMenu {
    root: MenuFolder,
    levels: Vec<Level>,
    callbacks: Vec<Box<dyn FnMut()>>,
    about: Text,
    has_tools: bool,
    greets: bool,
    interrupted: Option<Path>,
    saved: String,
}

struct Level {
    place: Place,
    list: List,
}

#[derive(Clone, PartialEq, Debug)]
enum Place {
    Folder(Path),
    Favorites,
}

type Path = Vec<usize>;

#[derive(Clone, PartialEq, Debug)]
enum Row {
    Favorites,
    Item(Path),
}

impl Level {
    fn new(place: Place) -> Self {
        Self { place, list: List::default() }
    }
}

impl PluginMenu {
    pub fn new(title: impl Into<Cow<'static, str>>) -> Self {
        Self {
            root: MenuFolder::new(title),
            levels: vec![Level::new(Place::Folder(Path::new()))],
            callbacks: Vec::new(),
            about: Text::Borrowed(""),
            has_tools: true,
            greets: true,
            interrupted: None,
            saved: String::new(),
        }
    }

    pub fn set_open_key(&mut self, keys: Key) {
        settings(|settings| (settings.open_key, settings.default_open_key) = (keys, keys));
    }

    pub fn set_theme(&mut self, theme: Theme) {
        set_theme(theme);
    }

    pub fn set_about(&mut self, text: impl Into<Cow<'static, str>>) {
        self.about = text.into();
    }

    pub fn hide_tools(&mut self) {
        self.has_tools = false;
    }

    pub fn add_tools(&mut self) {
        self.root.items.extend(tools::folder(core::mem::take(&mut self.about)).items);
        self.has_tools = false;
    }

    pub fn hide_greeting(&mut self) {
        self.greets = false;
    }

    pub fn callback(&mut self, function: impl FnMut() + 'static) {
        self.callbacks.push(Box::new(function));
    }

    pub fn run(mut self) -> ! {
        const GREETING_DELAY: u32 = 180;

        if self.has_tools {
            let mut folder = tools::folder(core::mem::take(&mut self.about));
            folder.is_hidden = true;
            self.root += folder;
        }
        self.load();
        self.root.wake();
        tools::prepare();
        frame::start_game();
        let mut greeting_in = if self.greets { GREETING_DELAY } else { 0 };
        loop {
            frame::wait();
            if !frame::is_game_in_front() {
                continue;
            }
            let open_key = settings(|settings| settings.open_key);
            if greeting_in > 0 {
                greeting_in -= 1;
                if greeting_in == 0 {
                    OSD::notify(format!("{}：{open_key} でメニュー", self.root.name));
                }
            }
            if Controller::is_only_key_pressed(open_key) {
                greeting_in = 0;
                self.open();
                self.root.wake();
                self.save();
            }
            for callback in &mut self.callbacks {
                callback();
            }
            self.root.run();
            tools::run();
        }
    }

    fn open(&mut self) {
        let Some(mut stage) = Stage::open() else { return };
        if let Some(path) = self.interrupted.take() {
            self.select(&path);
        }
        while !is_closing() {
            let rows = self.rows();
            self.level().list.fit(rows.len());
            let input = stage.show(|top, bottom| self.draw(&rows, top, bottom));
            if stage.is_leaving(input) {
                if self.levels.len() == 1 || is_closing() {
                    return;
                }
                self.levels.pop();
                continue;
            }
            if input.is(Key::Start) && self.can_open_tools() {
                let tools = Place::Folder(vec![self.root.items.len() - 1]);
                self.levels.push(Level::new(tools));
                continue;
            }
            let list = &mut self.level().list;
            match rows.get(list.selected) {
                Some(Row::Favorites) if input.is(Key::A) => self.levels.push(Level::new(Place::Favorites)),
                Some(Row::Item(path)) if input.is(Key::A) => self.select(path),
                Some(Row::Item(path)) if input.is(Key::X) => {
                    if let MenuItem::Entry(entry) = self.root.item(path) {
                        entry.open_settings();
                    }
                }
                Some(row @ Row::Item(path)) if input.is(Key::Y) => {
                    let is_favorite = self.root.item(path).is_favorite();
                    *is_favorite = !*is_favorite;
                    if let Some(index) = self.rows().iter().position(|other| other == row) {
                        self.level().list.select(index);
                    }
                }
                _ => list.handle(input.key, rows.len()),
            }
        }
    }

    fn select(&mut self, path: &[usize]) {
        match self.root.item(path) {
            MenuItem::Folder(_) => self.levels.push(Level::new(Place::Folder(path.into()))),
            MenuItem::Entry(entry) => {
                entry.select();
                if is_closing() {
                    self.interrupted = Some(path.into());
                }
            }
        }
    }

    fn level(&mut self) -> &mut Level {
        self.levels.last_mut().expect("the top level is never closed")
    }

    fn can_open_tools(&self) -> bool {
        self.has_tools && self.levels.len() == 1
    }

    fn rows(&mut self) -> Vec<Row> {
        let place = self.level().place.clone();
        let is_favorite = |item: &mut MenuItem| *item.is_favorite();
        match place {
            Place::Favorites => self.root.paths(is_favorite).into_iter().map(Row::Item).collect(),
            Place::Folder(path) => {
                let has_favorites = path.is_empty() && !self.root.paths(is_favorite).is_empty();
                let favorites = has_favorites.then_some(Row::Favorites);
                let folder = self.root.folder(&path);
                let visible = folder.items.iter().enumerate().filter(|(_, item)| !item.is_hidden());
                let items = visible.map(|(index, _)| Row::Item([&path[..], &[index]].concat()));
                favorites.into_iter().chain(items).collect()
            }
        }
    }

    fn draw(&mut self, rows: &[Row], top: &mut Canvas, bottom: &mut Canvas) {
        const FAVORITES: &str = "お気に入り";
        let can_open_tools = self.can_open_tools();
        let is_root = self.levels.len() == 1;
        let Level { place, list } = self.level();
        let (place, list) = (place.clone(), *list);

        let title = match &place {
            Place::Favorites => FAVORITES,
            Place::Folder(path) => &self.root.folder(path).name,
        };
        let area = draw_frame(top, title, &[]);
        list.draw(top, area, rows.len(), |top, index, row| match &rows[index] {
            Row::Favorites => {
                top.text(row.x, row.y, ICON_WIDTH, "★", Color::Yellow);
                top.text(row.x + ICON_WIDTH, row.y, row.width - ICON_WIDTH, FAVORITES, theme().text);
            }
            Row::Item(path) => self.root.item(path).draw(top, row),
        });

        let (mut name, mut note, mut error) = (Text::Borrowed(""), Text::Borrowed("項目がありません"), None);
        let mut buttons = Vec::new();
        match rows.get(list.selected) {
            Some(Row::Favorites) => {
                (name, note) = (FAVORITES.into(), "Y を押して印を付けた項目が、ここに集まります。".into());
                buttons.push((Key::A, "開く"));
            }
            Some(Row::Item(path)) => match self.root.item(path) {
                MenuItem::Folder(folder) => {
                    (name, note) = (folder.name.clone(), folder.note.clone());
                    buttons.extend([(Key::A, "開く"), (Key::Y, "★")]);
                }
                MenuItem::Entry(entry) => {
                    (name, note) = (entry.name.clone(), entry.note.clone());
                    error = entry.error().map(String::from);
                    buttons = entry.buttons();
                    buttons.push((Key::Y, "★"));
                }
            },
            None => {}
        }
        if can_open_tools {
            buttons.push((Key::Start, "ツール"));
        }
        buttons.push((Key::B, if is_root { "閉じる" } else { "戻る" }));
        let area = draw_frame(bottom, &name, &buttons);
        match error {
            Some(error) => bottom.paragraph(area, &error, Color::Red),
            None => bottom.paragraph(area, &note, theme().text),
        }
    }
}

impl<Item: Into<MenuItem>> AddAssign<Item> for PluginMenu {
    fn add_assign(&mut self, item: Item) {
        self.root += item;
    }
}

pub struct MenuFolder {
    name: Text,
    note: Text,
    items: Vec<MenuItem>,
    is_favorite: bool,
    is_hidden: bool,
    is_active: bool,
}

impl MenuFolder {
    pub fn new(name: impl Into<Cow<'static, str>>) -> Self {
        Self {
            name: name.into(),
            note: Text::Borrowed(""),
            items: Vec::new(),
            is_favorite: false,
            is_hidden: false,
            is_active: true,
        }
    }

    pub fn note(self, note: impl Into<Cow<'static, str>>) -> Self {
        Self { note: note.into(), ..self }
    }

    fn run(&mut self) -> bool {
        if self.is_active {
            self.is_active = self.items.iter_mut().fold(false, |is_active, item| {
                is_active
                    | match item {
                        MenuItem::Entry(entry) => entry.run(),
                        MenuItem::Folder(folder) => folder.run(),
                    }
            });
        }
        self.is_active
    }

    fn wake(&mut self) {
        self.is_active = true;
        for item in &mut self.items {
            if let MenuItem::Folder(folder) = item {
                folder.wake();
            }
        }
    }

    fn item(&mut self, path: &[usize]) -> &mut MenuItem {
        let (index, parents) = path.split_last().expect("the root folder is not an item");
        &mut self.folder(parents).items[*index]
    }

    fn folder(&mut self, path: &[usize]) -> &mut MenuFolder {
        path.iter().fold(self, |folder, index| match &mut folder.items[*index] {
            MenuItem::Folder(child) => child,
            MenuItem::Entry(_) => unreachable!("only folders can be entered"),
        })
    }

    fn paths(&mut self, selects: fn(&mut MenuItem) -> bool) -> Vec<Path> {
        let mut paths = Vec::new();
        for (index, item) in self.items.iter_mut().enumerate() {
            if selects(item) {
                paths.push(vec![index]);
            }
            if let MenuItem::Folder(folder) = item {
                let inner = folder.paths(selects).into_iter();
                paths.extend(inner.map(|path| [&[index], &path[..]].concat()));
            }
        }
        paths
    }
}

impl<Item: Into<MenuItem>> AddAssign<Item> for MenuFolder {
    fn add_assign(&mut self, item: Item) {
        self.items.push(item.into());
    }
}

#[doc(hidden)]
pub enum MenuItem {
    Entry(MenuEntry),
    Folder(MenuFolder),
}

impl From<MenuEntry> for MenuItem {
    fn from(entry: MenuEntry) -> Self {
        Self::Entry(entry)
    }
}

impl From<MenuFolder> for MenuItem {
    fn from(folder: MenuFolder) -> Self {
        Self::Folder(folder)
    }
}

const ICON_WIDTH: usize = 18;

impl MenuItem {
    fn is_hidden(&self) -> bool {
        match self {
            Self::Entry(entry) => entry.is_hidden,
            Self::Folder(folder) => folder.is_hidden,
        }
    }

    fn is_favorite(&mut self) -> &mut bool {
        match self {
            Self::Entry(entry) => &mut entry.is_favorite,
            Self::Folder(folder) => &mut folder.is_favorite,
        }
    }

    fn draw(&mut self, canvas: &mut Canvas, row: Area) {
        const STAR_WIDTH: usize = 14;
        if *self.is_favorite() {
            canvas.text(row.right() - STAR_WIDTH + 2, row.y, STAR_WIDTH, "★", Color::Yellow);
        }
        let name = match self {
            Self::Entry(entry) => {
                entry.draw_icon(canvas, row);
                &entry.name
            }
            Self::Folder(folder) => {
                canvas.fill(Area::new(row.x, row.y + 1, 5, 2), Color::Yellow);
                canvas.fill(Area::new(row.x, row.y + 3, 12, 8), Color::Yellow);
                &folder.name
            }
        };
        canvas.text(row.x + ICON_WIDTH, row.y, row.width - ICON_WIDTH - STAR_WIDTH, name, theme().text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::test_alone;

    fn nothing(_: &mut MenuEntry) {}

    fn menu() -> PluginMenu {
        let mut menu = PluginMenu::new("メニュー");
        menu += MenuEntry::new("先頭", nothing);
        let mut folder = MenuFolder::new("外側");
        folder += MenuEntry::new("手前", nothing);
        let mut inner = MenuFolder::new("内側");
        inner += MenuEntry::action("一番奥", nothing);
        folder += inner;
        menu += folder;
        menu
    }

    fn names(menu: &mut PluginMenu) -> Vec<Text> {
        let rows = menu.rows();
        let name = |row| match row {
            Row::Favorites => "★".into(),
            Row::Item(path) => match menu.root.item(&path) {
                MenuItem::Entry(entry) => entry.name.clone(),
                MenuItem::Folder(folder) => folder.name.clone(),
            },
        };
        rows.into_iter().map(name).collect()
    }

    #[test]
    fn rows_follow_the_opened_place() {
        let mut menu = menu();
        assert_eq!(names(&mut menu), ["先頭", "外側"]);
        menu.levels.push(Level::new(Place::Folder(vec![1])));
        assert_eq!(names(&mut menu), ["手前", "内側"]);
        menu.levels.push(Level::new(Place::Folder(vec![1, 1])));
        assert_eq!(names(&mut menu), ["一番奥"]);
    }

    #[test]
    fn favorites_are_collected_from_everywhere() {
        let mut menu = menu();
        for path in [&[0][..], &[1, 1], &[1, 1, 0]] {
            *menu.root.item(path).is_favorite() = true;
        }
        assert_eq!(names(&mut menu), ["★", "先頭", "外側"]);
        menu.levels.push(Level::new(Place::Favorites));
        assert_eq!(names(&mut menu), ["先頭", "内側", "一番奥"]);
        assert_eq!(menu.rows()[1], Row::Item(vec![1, 1]));
    }

    #[test]
    fn a_folder_rests_until_something_is_switched_on() {
        let _alone = test_alone();
        let mut menu = menu();
        let switch = |menu: &mut PluginMenu| {
            let MenuItem::Entry(entry) = menu.root.item(&[1, 0]) else { panic!() };
            entry.select();
            menu.root.wake();
            [(); 3].map(|()| menu.root.run())
        };
        assert_eq!(switch(&mut menu), [true; 3]);
        assert_eq!(switch(&mut menu), [false; 3], "後始末の1回は、最初の呼び出しで済んでいる");
        assert_eq!(switch(&mut menu), [true; 3]);
        assert!(
            !menu
                .root
                .items
                .iter()
                .any(|item| matches!(item, MenuItem::Entry(entry) if entry.is_activated()))
        );
    }

    #[test]
    fn hidden_items_are_not_listed() {
        let mut menu = menu();
        let MenuItem::Entry(entry) = menu.root.item(&[0]) else { panic!() };
        entry.hide();
        assert_eq!(names(&mut menu), ["外側"]);
        let MenuItem::Entry(entry) = menu.root.item(&[0]) else { panic!() };
        entry.show();
        assert_eq!(names(&mut menu), ["先頭", "外側"]);
    }

    #[test]
    fn every_kind_of_page_can_be_drawn() {
        let _alone = test_alone();
        let mut top = Canvas::new(340, 200, Color::Black).unwrap();
        let mut bottom = Canvas::new(280, 200, Color::Black).unwrap();
        let mut menu = menu();
        *menu.root.item(&[1, 1]).is_favorite() = true;
        let places =
            [Place::Folder(vec![]), Place::Folder(vec![1]), Place::Folder(vec![1, 1]), Place::Favorites];
        for place in places {
            menu.levels = vec![Level::new(place)];
            let rows = menu.rows();
            for selected in 0..rows.len() {
                menu.level().list.select(selected);
                menu.draw(&rows, &mut top, &mut bottom);
            }
        }
        let mut empty = PluginMenu::new("空");
        empty.draw(&[], &mut top, &mut bottom);
    }
}
