mod results;
mod scan;
mod value;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use results::ResultList;
pub use results::create_code as freeze;
use scan::{Results, Scan, ScanError, Store, World};
pub use value::Kind;
use value::{Comparison, Test};

use super::progress::Progress;
use super::regions::{self, Place};
use crate::controller::Key;
use crate::file::File;
use crate::gfx::{Area, Canvas, LINE_HEIGHT};
use crate::process::MappedRange;
use crate::ui::{Keyboard, List, MessageBox, Stage, draw_frame, is_closing, theme};

#[derive(Clone, Copy, PartialEq)]
enum Method {
    Value(Comparison),
    Previous(Comparison),
    IncreasedBy,
    DecreasedBy,
    Unknown,
}

impl Method {
    const FIRST: [Self; 7] = [
        Self::Value(Comparison::Equal),
        Self::Value(Comparison::NotEqual),
        Self::Value(Comparison::Greater),
        Self::Value(Comparison::GreaterOrEqual),
        Self::Value(Comparison::Less),
        Self::Value(Comparison::LessOrEqual),
        Self::Unknown,
    ];
    const NEXT: [Self; 12] = [
        Self::Value(Comparison::Equal),
        Self::Previous(Comparison::NotEqual),
        Self::Previous(Comparison::Equal),
        Self::Previous(Comparison::Greater),
        Self::Previous(Comparison::Less),
        Self::IncreasedBy,
        Self::DecreasedBy,
        Self::Value(Comparison::NotEqual),
        Self::Value(Comparison::Greater),
        Self::Value(Comparison::GreaterOrEqual),
        Self::Value(Comparison::Less),
        Self::Value(Comparison::LessOrEqual),
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Value(Comparison::Equal) => "決めた値と同じ",
            Self::Value(Comparison::NotEqual) => "決めた値と違う",
            Self::Value(Comparison::Greater) => "決めた値より大きい",
            Self::Value(Comparison::GreaterOrEqual) => "決めた値以上",
            Self::Value(Comparison::Less) => "決めた値より小さい",
            Self::Value(Comparison::LessOrEqual) => "決めた値以下",
            Self::Previous(Comparison::Equal) => "前から変わらない",
            Self::Previous(Comparison::Greater) => "前より増えた",
            Self::Previous(Comparison::Less) => "前より減った",
            Self::Previous(_) => "前から変わった",
            Self::IncreasedBy => "前から決めた数だけ増えた",
            Self::DecreasedBy => "前から決めた数だけ減った",
            Self::Unknown => "値がわからない",
        }
    }

    fn uses_value(self) -> bool {
        matches!(self, Self::Value(_) | Self::IncreasedBy | Self::DecreasedBy)
    }
}

pub struct Search {
    kind: Kind,
    method: Method,
    value: u64,
    tolerance: f64,
    is_hex: bool,
    place: Place,
    step: usize,
    results: Option<Results>,
    undo: Option<Results>,
    list: List,
    results_list: ResultList,
}

#[derive(Clone, Copy, PartialEq)]
enum Item {
    Kind,
    Method,
    Value,
    Range,
    Step,
    Run,
    Results,
    Undo,
    Reset,
}

const ITEMS: [Item; 9] = [
    Item::Kind,
    Item::Method,
    Item::Value,
    Item::Range,
    Item::Step,
    Item::Run,
    Item::Results,
    Item::Undo,
    Item::Reset,
];

const FILES: [&str; 2] = ["search1.tmp", "search2.tmp"];

impl Search {
    pub fn new() -> Self {
        Self {
            kind: Kind::U32,
            method: Method::Value(Comparison::Equal),
            value: 0,
            tolerance: 1.0,
            is_hex: false,
            place: Place::All,
            step: 4,
            results: None,
            undo: None,
            list: List::START,
            results_list: ResultList::default(),
        }
    }

    pub fn open(&mut self) {
        let Some(mut stage) = Stage::open() else { return };
        loop {
            let input = stage.show(|top, bottom| self.draw(top, bottom));
            if stage.is_leaving(input) {
                return;
            }
            let item = ITEMS[self.list.selected];
            if input.is(Key::X) {
                self.run(&mut stage);
            } else if input.is(Key::Y) && item == Item::Value {
                self.is_hex = !self.is_hex;
            } else if input.is(Key::Y) {
                self.show_results();
            } else if input.is(Key::A) {
                self.choose(item, &mut stage);
            } else {
                self.list.handle(input.key, ITEMS.len());
            }
            if is_closing() {
                return;
            }
        }
    }

    fn choose(&mut self, item: Item, stage: &mut Stage) {
        let is_first = self.results.is_none();
        match item {
            Item::Kind | Item::Range | Item::Step if !is_first => {
                MessageBox::show("これを変えるには、先に「最初からやり直す」を選んでください。");
            }
            Item::Kind => {
                let selected = Kind::ALL.iter().position(|kind| *kind == self.kind).unwrap_or(0);
                if let Some(choice) = Keyboard::new("値の種類").choose_from(selected, &Kind::NAMES) {
                    self.kind = Kind::ALL[choice];
                    self.value = 0;
                    self.step = self.kind.size().min(4);
                }
            }
            Item::Method => {
                let methods = if is_first { &Method::FIRST[..] } else { &Method::NEXT[..] };
                let names: Vec<&str> = methods.iter().map(|method| method.name()).collect();
                let selected = methods.iter().position(|method| *method == self.method).unwrap_or(0);
                if let Some(choice) = Keyboard::new("条件").choose_from(selected, &names) {
                    self.method = methods[choice];
                }
            }
            Item::Value => {
                if let Some((value, tolerance)) = type_value(self.kind, self.is_hex, None) {
                    (self.value, self.tolerance) = (value, tolerance);
                }
            }
            Item::Range => {
                if let Some(place) = Place::choose("調べる範囲", &regions::writable()) {
                    self.place = place;
                }
            }
            Item::Step => {
                let steps = [1, 2, 4];
                let selected = steps.iter().position(|step| *step == self.step).unwrap_or(2);
                let options = ["1バイトごと（漏れなく調べる）", "2バイトごと", "4バイトごと（速い）"];
                if let Some(choice) = Keyboard::new("調べる間隔").choose_from(selected, &options) {
                    self.step = steps[choice];
                }
            }
            Item::Run => self.run(stage),
            Item::Results => self.show_results(),
            Item::Undo => {
                if let Some(undo) = self.undo.take() {
                    self.results = Some(undo);
                    self.results_list = ResultList::default();
                } else {
                    MessageBox::show("戻せる結果がありません。戻せるのは1回分だけです。");
                }
            }
            Item::Reset => self.reset(),
        }
    }

    fn reset(&mut self) {
        (self.results, self.undo) = (None, None);
        self.results_list = ResultList::default();
        if !Method::FIRST.contains(&self.method) {
            self.method = Method::FIRST[0];
        }
        for file in FILES.into_iter().filter(|file| File::exists(file)) {
            File::remove(file);
        }
    }

    fn show_results(&mut self) {
        match &self.results {
            Some(results) if results.count > 0 => self.results_list.open(results, self.is_hex),
            Some(_) => MessageBox::show("見つかった場所がありません。"),
            None => MessageBox::show("まだ検索していません。"),
        }
    }

    fn test(&self) -> Test {
        let negative = if self.kind.is_float() {
            self.value ^ 1 << (self.kind.size() * 8 - 1)
        } else {
            self.value.wrapping_neg() & self.kind.max()
        };
        match self.method {
            Method::Value(comparison) => Test::value(self.kind, comparison, self.value, self.tolerance),
            Method::Previous(comparison) => Test::previous(comparison),
            Method::IncreasedBy => Test::Difference(self.value),
            Method::DecreasedBy => Test::Difference(negative),
            Method::Unknown => Test::Any,
        }
    }

    fn run(&mut self, stage: &mut Stage) {
        let mut memory = GameMemory::default();
        self.undo = None;
        let scan = match &self.results {
            Some(results) => Scan::next(results, self.test(), &mut memory),
            None => {
                let ranges = self.place.select(regions::writable());
                let ranges = ranges.into_iter().map(regions::whole_pages).collect();
                Scan::first(self.kind, self.step, self.test(), ranges)
            }
        };
        match scan.and_then(|scan| finish(scan, &mut memory, stage)) {
            Ok(Some(results)) => {
                self.undo = self.results.replace(results);
                self.results_list = ResultList::default();
                if self.method == Method::Unknown {
                    self.method = Method::Previous(Comparison::NotEqual);
                }
            }
            Ok(None) => {}
            Err(ScanError::Store) => {
                MessageBox::show("SDカードに結果を書けませんでした。空き容量を確かめてください。");
            }
            Err(ScanError::Memory) => MessageBox::show("プラグインのメモリが足りません。"),
        }
    }

    fn draw(&self, top: &mut Canvas, bottom: &mut Canvas) {
        const NAME_WIDTH: usize = 96;
        let theme = theme();
        let is_first = self.results.is_none();
        let area = draw_frame(top, "メモリ検索", &[]);
        self.list.draw(top, area, ITEMS.len(), |top, index, row| {
            let (name, value) = self.describe(ITEMS[index]);
            let is_locked = !is_first && matches!(ITEMS[index], Item::Kind | Item::Range | Item::Step);
            let is_unused = ITEMS[index] == Item::Value && !self.method.uses_value();
            let color = if is_locked || is_unused { theme.hint } else { theme.text };
            top.text(row.x, row.y, row.width, name, theme.text);
            top.text(row.x + NAME_WIDTH, row.y, row.width - NAME_WIDTH, &value, color);
        });

        let item = ITEMS[self.list.selected];
        let mut buttons = alloc::vec![(Key::A, "決める"), (Key::X, "検索する")];
        buttons.push(match item {
            Item::Value => (Key::Y, if self.is_hex { "10進数にする" } else { "16進数にする" }),
            _ => (Key::Y, "結果を見る"),
        });
        buttons.push((Key::B, "戻る"));
        let area = draw_frame(bottom, "", &buttons);
        let status = match &self.results {
            None => "見えている数などを決めて、X で検索します。\n\n\
                     そのあとゲームに戻って値を変え、また検索すると、当てはまる場所が絞られていきます。"
                .into(),
            Some(results) => format!("{}件見つかりました。", results.count),
        };
        bottom.paragraph(area, &status, theme.text);
        if let Some(results) = &self.results {
            let area = Area { y: area.y + LINE_HEIGHT * 2, height: area.height - LINE_HEIGHT * 2, ..area };
            let lines: Vec<String> =
                results.hits.iter().take(6).map(|hit| results::describe(results, hit, self.is_hex)).collect();
            bottom.lines(area, lines.iter().map(String::as_str), theme.hint);
        }
    }

    fn describe(&self, item: Item) -> (&'static str, String) {
        match item {
            Item::Kind => {
                let index = Kind::ALL.iter().position(|kind| *kind == self.kind).unwrap_or(0);
                ("値の種類", Kind::NAMES[index].into())
            }
            Item::Method => ("条件", self.method.name().into()),
            Item::Value => ("値", self.kind.format(self.value, self.is_hex)),
            Item::Range => ("範囲", self.place.describe()),
            Item::Step => ("間隔", format!("{}バイトごと", self.step)),
            Item::Run => ("検索する", String::new()),
            Item::Results => {
                let count = self.results.as_ref().map(|results| format!("{}件", results.count));
                ("結果を見る", count.unwrap_or_default())
            }
            Item::Undo => ("1つ前に戻す", String::new()),
            Item::Reset => ("最初からやり直す", String::new()),
        }
    }
}

pub fn type_value(kind: Kind, is_hex: bool, initial: Option<u64>) -> Option<(u64, f64)> {
    let mut keyboard = Keyboard::new("値").max_u64(kind.max()).max_length(24);
    if let Some(initial) = initial {
        keyboard = keyboard.initial(kind.format(initial, is_hex));
    }
    if kind.is_float() {
        let (value, digits) = keyboard.open_fraction()?;
        let tolerance = (0..digits).fold(1.0, |tolerance, _| tolerance / 10.0);
        return Some((kind.bits_of(value), tolerance));
    }
    let value = if is_hex { keyboard.open_hex_u64() } else { keyboard.open_u64() };
    value.map(|value| (value, 0.0))
}

fn finish(
    mut scan: Scan<File>,
    memory: &mut GameMemory,
    stage: &mut Stage,
) -> Result<Option<Results>, ScanError> {
    const PAGES: u32 = 32;

    let mut progress = Progress::new(stage, "検索しています");
    loop {
        for _ in 0..PAGES {
            if scan.advance(memory)? {
                return scan.finish().map(Some);
            }
        }
        if !progress.update(scan.done, scan.total) {
            return Ok(None);
        }
    }
}

#[derive(Default)]
struct GameMemory {
    mapped: MappedRange,
}

impl World for GameMemory {
    type Store = File;

    fn memory(&mut self, address: u32, size: usize) -> Option<&[u8]> {
        let is_mapped = self.mapped.contains(address, size);
        is_mapped.then(|| unsafe { core::slice::from_raw_parts(address as usize as *const u8, size) })
    }

    fn create(&mut self, slot: usize) -> Option<File> {
        File::create(FILES[slot])
    }

    fn open(&mut self, slot: usize) -> Option<File> {
        File::open(FILES[slot])
    }
}

impl Store for File {
    fn read_at(&self, offset: u32, buffer: &mut [u8]) -> Option<usize> {
        File::read_at(self, offset, buffer)
    }

    fn write_at(&self, offset: u32, content: &[u8]) -> bool {
        File::write_at(self, offset, content)
    }
}
