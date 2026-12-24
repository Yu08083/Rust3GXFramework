use alloc::borrow::Cow;
use alloc::format;
use alloc::string::{String, ToString};
use core::fmt::Display;

use crate::controller::Key;
use crate::gfx::{Area, Canvas, Color, LINE_HEIGHT, text_width};
use crate::ui::{List, Stage, draw_frame, theme};

pub struct Keyboard {
    title: Cow<'static, str>,
    max: u64,
    max_length: usize,
    initial: String,
    page: usize,
}

impl Keyboard {
    pub fn new(title: impl Into<Cow<'static, str>>) -> Self {
        let max = u64::from(u32::MAX);
        Self { title: title.into(), max, max_length: 40, initial: String::new(), page: 0 }
    }

    pub fn max(self, max: u32) -> Self {
        Self { max: max.into(), ..self }
    }

    pub fn max_length(self, max_length: usize) -> Self {
        Self { max_length, ..self }
    }

    pub fn initial(self, value: impl Display) -> Self {
        Self { initial: value.to_string(), ..self }
    }

    pub fn open(self) -> Option<u32> {
        self.open_u64().map(|value| value as u32)
    }

    pub fn open_hex(self) -> Option<u32> {
        self.open_hex_u64().map(|value| value as u32)
    }

    pub fn open_float(self) -> Option<f32> {
        self.open_f64().map(|value| value as f32)
    }

    pub fn open_text(self) -> Option<String> {
        let limit = format!("{}文字まで", self.max_length);
        self.input(&TEXT, &limit, |text| Some(text.to_string()))
    }

    pub(crate) fn open_letters(self) -> Option<String> {
        Self { page: LETTERS, ..self }.open_text()
    }

    pub(crate) fn max_u64(self, max: u64) -> Self {
        Self { max, ..self }
    }

    pub(crate) fn open_u64(self) -> Option<u64> {
        let limit = format!("0〜{}", self.max);
        self.input(&[DECIMAL], &limit, |text| self.integer(text, 10))
    }

    pub(crate) fn open_hex_u64(self) -> Option<u64> {
        let limit = format!("0〜{:X}（16進数）", self.max);
        self.input(&[HEXADECIMAL], &limit, |text| self.integer(text, 16))
    }

    pub(crate) fn open_digits<T>(self, limit: &str, parse: impl Fn(&str) -> Option<T>) -> Option<T> {
        self.input(&[HEXADECIMAL], limit, parse)
    }

    pub(crate) fn open_pattern<T>(self, limit: &str, parse: impl Fn(&str) -> Option<T>) -> Option<T> {
        self.input(&[PATTERN], limit, parse)
    }

    pub(crate) fn open_f64(self) -> Option<f64> {
        self.open_fraction().map(|(value, _)| value)
    }

    pub(crate) fn open_fraction(self) -> Option<(f64, usize)> {
        self.input(&[FRACTION], "", |text| {
            let digits = text.split_once('.').map_or(0, |(_, digits)| digits.len());
            text.parse().ok().map(|value| (value, digits))
        })
    }

    pub fn choose(self, options: &[&str]) -> Option<usize> {
        self.choose_from(0, options)
    }

    pub fn choose_from(self, selected: usize, options: &[&str]) -> Option<usize> {
        let mut stage = Stage::open()?;
        let mut list = List::default();
        list.select(selected.min(options.len().saturating_sub(1)));
        loop {
            let input = stage.show(|top, bottom| {
                let area = draw_frame(top, &self.title, &[]);
                list.draw(top, area, options.len(), |top, index, row| {
                    top.text(row.x, row.y, row.width, options[index], theme().text);
                });
                draw_frame(bottom, "", &[(Key::A, "決定"), (Key::B, "やめる")]);
            });
            if input.is(Key::A) && !options.is_empty() {
                return Some(list.selected);
            }
            if input.is(Key::B) {
                return None;
            }
            list.handle(input.key, options.len());
        }
    }

    fn integer(&self, text: &str, radix: u32) -> Option<u64> {
        u64::from_str_radix(text, radix).ok().filter(|value| *value <= self.max)
    }

    fn input<T>(&self, pages: &[Page], limit: &str, parse: impl Fn(&str) -> Option<T>) -> Option<T> {
        let mut stage = Stage::open()?;
        stage.repeating = Key::DPAD | Key::B;
        let mut keypad = Keypad::new(pages, self.max_length, self.initial.clone());
        keypad.page = self.page;
        let guide = keypad.guide();
        loop {
            let value = parse(&keypad.text);
            let input = stage.show(|top, bottom| {
                let is_valid = value.is_some() || keypad.text.is_empty();
                draw_input(top, &self.title, &keypad.text, limit, is_valid);
                let area = draw_frame(bottom, "", guide);
                keypad.draw(bottom, area);
            });
            if input.is(Key::X) && value.is_some() {
                return value;
            }
            if input.is(Key::Select) || (input.is(Key::B) && keypad.text.pop().is_none()) {
                return None;
            }
            keypad.handle(input.key);
            if let Some((x, y)) = input.touch {
                keypad.touch(x, y);
            }
        }
    }
}

fn draw_input(canvas: &mut Canvas, title: &str, text: &str, limit: &str, is_valid: bool) {
    let theme = theme();
    let area = draw_frame(canvas, title, &[]);
    let line = Area::new(area.x, area.y + 24, area.width - 6, LINE_HEIGHT);
    let mut shown = text;
    while text_width(shown) > line.width {
        shown = &shown[shown.chars().next().map_or(0, char::len_utf8)..];
    }
    canvas.text(line.x, line.y, line.width, shown, if is_valid { theme.text } else { Color::Red });
    canvas.fill(Area::new(line.x + text_width(shown), line.bottom(), 6, 1), theme.text);
    canvas.text(area.x, line.bottom() + 16, area.width, limit, theme.hint);
}

type Page = &'static [&'static str];

const DECIMAL: Page = &["789", "456", "123", "0"];
const HEXADECIMAL: Page = &["CDEF", "89AB", "4567", "0123"];
const PATTERN: Page = &["CDEF", "89AB", "4567", "0123", "?"];
const FRACTION: Page = &["789", "456", "123", "0.-"];
const LETTERS: usize = 2;
const TEXT: [Page; 5] = [
    &[
        "あかさたなはまやらわ",
        "いきしちにひみ「り」",
        "うくすつぬふむゆるを",
        "えけせてねへめ、れ。",
        "おこそとのほもよろん",
    ],
    &[
        "アカサタナハマヤラワ",
        "イキシチニヒミ・リー",
        "ウクスツヌフムユルヲ",
        "エケセテネヘメ！レ？",
        "オコソトノホモヨロン",
    ],
    &["1234567890", "qwertyuiop", "asdfghjkl-", "zxcvbnm,._", " "],
    &["1234567890", "QWERTYUIOP", "ASDFGHJKL-", "ZXCVBNM,._", " "],
    &["!\"#$%&'()*", "+/:;<=>?@[", "\\]^`{|}~「」", "、。・ー！？…〜々　", "★☆●○◆◇♪→←　"],
];

struct Keypad<'a> {
    pages: &'a [Page],
    page: usize,
    row: usize,
    column: usize,
    text: String,
    max_length: usize,
    area: Area,
}

impl<'a> Keypad<'a> {
    fn new(pages: &'a [Page], max_length: usize, text: String) -> Self {
        Self { pages, page: 0, row: 1, column: 1, text, max_length, area: Area::new(0, 0, 0, 0) }
    }

    fn guide(&self) -> &'static [(Key, &'static str)] {
        if self.pages.len() > 1 {
            &[
                (Key::A, "入力"),
                (Key::B, "消す"),
                (Key::Y, "゛゜小"),
                (Key::R, "文字の種類"),
                (Key::X, "決定"),
                (Key::Select, "やめる"),
            ]
        } else {
            &[(Key::A, "入力"), (Key::B, "消す"), (Key::X, "決定"), (Key::Select, "やめる")]
        }
    }

    fn rows(&self) -> Page {
        self.pages[self.page]
    }

    fn handle(&mut self, key: Key) {
        if key.contains(Key::R) {
            self.page = (self.page + 1) % self.pages.len();
        } else if key.contains(Key::L) {
            self.page = self.page.checked_sub(1).unwrap_or(self.pages.len() - 1);
        }
        let height = self.rows().len();
        if key.contains(Key::DPadUp) {
            self.row = self.row.checked_sub(1).unwrap_or(height - 1);
        } else if key.contains(Key::DPadDown) {
            self.row = (self.row + 1) % height;
        }
        self.row = self.row.min(height - 1);
        let width = self.rows()[self.row].chars().count();
        self.column = self.column.min(width - 1);
        if key.contains(Key::DPadLeft) {
            self.column = self.column.checked_sub(1).unwrap_or(width - 1);
        } else if key.contains(Key::DPadRight) {
            self.column = (self.column + 1) % width;
        }
        if key.contains(Key::A) {
            self.press();
        }
        if key.contains(Key::Y)
            && let Some(last) = self.text.pop()
        {
            self.text.push(change(last));
        }
    }

    fn press(&mut self) {
        let character = self.rows()[self.row].chars().nth(self.column).unwrap_or(BLANK);
        if character != BLANK && self.text.chars().count() < self.max_length {
            self.text.push(character);
        }
    }

    fn touch(&mut self, x: usize, y: usize) {
        for (row, characters) in self.rows().iter().enumerate() {
            for column in 0..characters.chars().count() {
                if self.key_area(row, column).contains(x, y) {
                    (self.row, self.column) = (row, column);
                    return self.press();
                }
            }
        }
    }

    fn key_area(&self, row: usize, column: usize) -> Area {
        const LARGEST: (usize, usize) = (50, 34);
        let (rows, columns) = (self.rows().len(), self.rows()[0].chars().count());
        let width = (self.area.width / columns).min(LARGEST.0);
        let height = (self.area.height / rows).min(LARGEST.1);
        let left = self.area.x + (self.area.width - width * columns) / 2;
        let top = self.area.y + (self.area.height - height * rows) / 2;
        Area::new(left + column * width, top + row * height, width - 2, height - 2)
    }

    fn draw(&mut self, canvas: &mut Canvas, area: Area) {
        self.area = area;
        let theme = theme();
        let mut buffer = [0; 4];
        for (row, characters) in self.rows().iter().enumerate() {
            for (column, character) in characters.chars().enumerate() {
                let key = self.key_area(row, column);
                if (row, column) == (self.row, self.column) {
                    canvas.fill(key, theme.selection);
                }
                if character == BLANK {
                    continue;
                }
                let label = if character == ' ' { "空白" } else { character.encode_utf8(&mut buffer) };
                canvas.outline(key, theme.hint);
                let x = key.x + key.width.saturating_sub(text_width(label)) / 2;
                canvas.text(x, key.y + (key.height - LINE_HEIGHT) / 2, key.width + 12, label, theme.text);
            }
        }
    }
}

const BLANK: char = '　';

fn change(character: char) -> char {
    const CYCLES: &str = "あぁ いぃ うぅ えぇ おぉ かが きぎ くぐ けげ こご さざ しじ すず せぜ そぞ ただ ちぢ つっづ てで とど \
        はばぱ ひびぴ ふぶぷ へべぺ ほぼぽ やゃ ゆゅ よょ わゎ \
        アァ イィ ウゥヴ エェ オォ カガヵ キギ クグ ケゲヶ コゴ サザ シジ スズ セゼ ソゾ タダ チヂ ツッヅ テデ トド \
        ハバパ ヒビピ フブプ ヘベペ ホボポ ヤャ ユュ ヨョ ワヮ";
    if character.is_ascii_lowercase() {
        return character.to_ascii_uppercase();
    }
    if character.is_ascii_uppercase() {
        return character.to_ascii_lowercase();
    }
    let cycle = CYCLES.split_whitespace().find(|cycle| cycle.contains(character));
    let next = |cycle: &str| cycle.chars().cycle().skip_while(|other| *other != character).nth(1);
    cycle.and_then(next).unwrap_or(character)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keypad(page: Page) -> Keypad<'static> {
        Keypad::new(Box::leak(Box::new([page])), 12, String::new())
    }

    fn type_keys(page: Page, keys: &[Key]) -> String {
        let mut keypad = keypad(page);
        keys.iter().for_each(|key| keypad.handle(*key));
        keypad.text
    }

    #[test]
    fn the_cursor_stays_on_the_keys() {
        assert_eq!(type_keys(DECIMAL, &[Key::A]), "5");
        let down_to_zero = [Key::DPadDown, Key::DPadDown, Key::A];
        assert_eq!(type_keys(DECIMAL, &down_to_zero), "0", "短い行では右端に寄る");
        assert_eq!(type_keys(DECIMAL, &[Key::DPadUp, Key::DPadUp, Key::A]), "0", "上下で回り込む");
        let left_edge = [Key::DPadLeft, Key::DPadLeft, Key::A, Key::DPadRight, Key::A];
        assert_eq!(type_keys(DECIMAL, &left_edge), "64", "左右で回り込む");
        assert_eq!(type_keys(DECIMAL, &[Key::A; 20]).len(), 12);
    }

    #[test]
    fn every_key_can_be_touched() {
        for page in [DECIMAL, HEXADECIMAL, PATTERN, FRACTION].into_iter().chain(TEXT) {
            let mut keypad = keypad(page);
            keypad.max_length = 100;
            keypad.area = Area::new(12, 9, 256, 138);
            for (row, characters) in page.iter().enumerate() {
                for (column, character) in characters.chars().enumerate() {
                    let key = keypad.key_area(row, column);
                    assert!(key.right() <= 268 && key.bottom() <= 147 && key.width >= 20 && key.height >= 20);
                    keypad.text.clear();
                    keypad.touch(key.x + key.width / 2, key.y + key.height / 2);
                    assert_eq!(keypad.text.chars().next().unwrap_or(BLANK), character);
                }
            }
            keypad.text.clear();
            keypad.touch(0, 0);
            assert_eq!(keypad.text, "");
        }
    }

    #[test]
    fn pages_change_without_losing_the_cursor() {
        let mut keypad = Keypad::new(&TEXT, 10, String::new());
        for key in [Key::DPadUp, Key::DPadLeft, Key::DPadLeft, Key::DPadUp, Key::A, Key::R, Key::R, Key::A] {
            keypad.handle(key);
        }
        assert_eq!(keypad.text, "ん ", "短い行では右端に寄る");
        keypad.handle(Key::L);
        keypad.handle(Key::A);
        assert_eq!(keypad.text, "ん オ");
    }

    #[test]
    fn letters_change_in_cycles() {
        let cycle = |first: char| -> String {
            core::iter::successors(Some(first), |last| Some(change(*last))).take(4).collect()
        };
        assert_eq!(cycle('は'), "はばぱは");
        assert_eq!(cycle('つ'), "つっづつ");
        assert_eq!(cycle('a'), "aAaA");
        assert_eq!(cycle('ん'), "んんんん");
        assert_eq!(cycle('カ'), "カガヵカ");
    }

    #[test]
    fn every_key_has_a_glyph() {
        let missing = |character: char| text_width(&character.to_string()) == 6 && !character.is_ascii();
        let keys = TEXT.iter().flat_map(|page| page.iter()).flat_map(|row| row.chars());
        assert_eq!(keys.filter(|character| missing(*character)).collect::<String>(), "");
    }

    #[test]
    fn integers_respect_the_maximum() {
        let keyboard = Keyboard::new("").max(0x1FF);
        assert!(TEXT[LETTERS][1].starts_with("qwerty"));
        assert_eq!(keyboard.integer("511", 10), Some(511));
        assert_eq!(keyboard.integer("512", 10), None);
        assert_eq!(keyboard.integer("1FF", 16), Some(0x1FF));
        assert_eq!(keyboard.integer("", 10), None);
        assert_eq!(Keyboard::new("").integer("4294967296", 10), None, "32bit に収まらない");
    }
}
