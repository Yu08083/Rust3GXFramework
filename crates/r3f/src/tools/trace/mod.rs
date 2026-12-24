mod access;
mod points;
mod record;
mod registers;
mod stop;

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use access::{AccessKind, Watch};
use points::{Condition, Crash, Point, TRACES};
use record::{Origin, Record, Snapshot};

pub use access::{resume, suspend, update_catching};
pub use points::{abandon, hold_records};
pub use stop::advance;

use crate::arm::{Registers, disassemble};
use crate::clock::DateTime;
use crate::code;
use crate::controller::Key;
use crate::exception::Fault;
use crate::file::File;
use crate::gfx::{Area, Color};
use crate::tools::names;
use crate::tools::viewer::{self, View};
use crate::ui::{Keyboard, List, MessageBox, draw_frame, is_closing, theme};

pub fn run() {
    if points::is_stopped() {
        stop::open();
    }
}

pub fn on_exception(fault: &Fault, registers: &mut Registers) -> bool {
    if fault.is_watchpoint() {
        access::on_access(fault.address, registers);
        return true;
    }
    access::on_crash(Crash { kind: fault.kind(), address: fault.address }, registers)
}

#[derive(Clone, Copy, PartialEq)]
pub enum Mark {
    Traced,
    Stops,
}

pub fn mark(address: u32) -> Option<Mark> {
    let (_, point) = points::find(address)?;
    Some(if point.stops() { Mark::Stops } else { Mark::Traced })
}

pub fn stopped_at() -> Option<u32> {
    points::stopped().map(|registers| registers.pc)
}

pub fn add(address: u32, stops: bool) {
    match points::trace(address) {
        Ok((_, point)) => point.set_stops(stops),
        Err(error) => MessageBox::show(format!("{error}")),
    }
}

pub fn remove(address: u32) {
    if let Some((index, _)) = points::find(address) {
        points::remove(index);
    }
}

pub fn watch(address: u32, size: u32) {
    let kinds = [AccessKind::Write, AccessKind::Read, AccessKind::Both];
    let title = format!("{address:08X}（{size}バイト）を監視する");
    let Some(choice) = Keyboard::new(title).choose(&kinds.map(AccessKind::describe)) else { return };
    match access::watch(address, size, kinds[choice]) {
        Ok(_) => MessageBox::show(
            "監視を始めました。ゲームに戻って、値が変わるような操作をしてください。\n\n\
             見つかった命令は、「ツール」の「デバッガー」に出ます。",
        ),
        Err(error) => MessageBox::show(format!("{error}")),
    }
}

impl AccessKind {
    fn describe(self) -> &'static str {
        match self {
            Self::Read => "読んだ命令を調べる",
            Self::Write => "書き込んだ命令を調べる",
            Self::Both => "どちらも調べる",
        }
    }
}

#[derive(Clone, Copy)]
enum Subject {
    Execution(usize, &'static Point),
    Access(usize, &'static Watch),
}

impl Subject {
    fn all() -> Vec<Self> {
        let executions = points::traces().map(|(index, point)| Self::Execution(index, point));
        executions.chain(access::watches().map(|(index, watch)| Self::Access(index, watch))).collect()
    }

    fn record(self) -> usize {
        match self {
            Self::Execution(index, _) => index,
            Self::Access(index, _) => TRACES + index,
        }
    }

    fn address(self) -> u32 {
        match self {
            Self::Execution(_, point) => point.address(),
            Self::Access(_, watch) => watch.address(),
        }
        .unwrap_or(0)
    }

    fn stops(self) -> bool {
        match self {
            Self::Execution(_, point) => point.stops(),
            Self::Access(_, watch) => watch.stops(),
        }
    }

    fn set_stops(self, stops: bool) {
        match self {
            Self::Execution(_, point) => point.set_stops(stops),
            Self::Access(_, watch) => watch.set_stops(stops),
        }
    }

    fn remove(self) {
        match self {
            Self::Execution(index, _) => points::remove(index),
            Self::Access(index, _) => access::remove(index),
        }
    }

    fn title(self) -> String {
        let name = describe(self.address());
        match self {
            Self::Execution(..) => name,
            Self::Access(_, watch) => {
                let kind = match watch.kind() {
                    AccessKind::Read => "読む",
                    AccessKind::Write => "書く",
                    AccessKind::Both => "読み書き",
                };
                format!("{kind} {name}")
            }
        }
    }

    fn explain(self) -> String {
        let address = self.address();
        let action = if self.stops() {
            "動いたら止めます。"
        } else {
            "動くたびに記録しています。"
        };
        match self {
            Self::Execution(_, point) => {
                let text = code::visible(address).map_or(String::new(), |word| disassemble(word, address));
                let condition = point.condition().map_or(String::new(), |Condition { register, value }| {
                    format!("\n条件　{} が {value:08X} のとき", Registers::NAMES[register])
                });
                format!("{text}\n{action}{condition}")
            }
            Self::Access(_, watch) => {
                format!("{}バイトを監視しています。\n触る命令が{action}", watch.size())
            }
        }
    }

    fn origin(self, origin: u32) -> (&'static str, u32) {
        match self {
            Self::Execution(..) => ("呼出元", registers::caller(origin)),
            Self::Access(..) => ("命令", origin),
        }
    }
}

pub fn open() {
    let Some(mut stage) = names::open_stage() else { return };
    let mut list = List::default();
    loop {
        let subjects = Subject::all();
        list.fit(subjects.len());
        let selected = subjects.get(list.selected).copied();
        let input = stage.show(|top, bottom| {
            let theme = theme();
            let area = draw_frame(top, "デバッガー", &[]);
            list.draw(top, area, subjects.len(), |top, index, row| {
                const COUNT: usize = 72;
                let subject = subjects[index];
                let color = if subject.stops() { Color::Red } else { Color::Green };
                top.fill(Area::new(row.x, row.y + 2, 8, 8), color);
                top.text(row.x + 14, row.y, row.width - 14 - COUNT, &subject.title(), theme.text);
                let hits = points::records()[subject.record()].as_ref().map_or(0, |record| record.hits);
                top.text(row.x + row.width - COUNT, row.y, COUNT, &format!("{hits:>8}回"), theme.text);
            });
            let mut buttons = Vec::new();
            if let Some(subject) = selected {
                let stop = if subject.stops() { "止めない" } else { "止める" };
                buttons.extend([(Key::A, "詳しく見る"), (Key::Y, stop)]);
            }
            buttons.extend([(Key::X, "その他"), (Key::B, "戻る")]);
            let area = draw_frame(bottom, "", &buttons);
            bottom.paragraph(area, &selected.map_or(HELP.into(), Subject::explain), theme.text);
        });
        if stage.is_leaving(input) {
            return;
        }
        match selected {
            Some(subject) if input.is(Key::A) => open_details(subject),
            Some(subject) if input.is(Key::Y) => subject.set_stops(!subject.stops()),
            _ if input.is(Key::X) => choose(selected),
            _ => list.handle(input.key, subjects.len()),
        }
        if is_closing() {
            return;
        }
    }
}

const HELP: &str = "まだ何も記録していません。\n\n\
    メモリビューアで命令や値を選び、X の「実行を記録する」「動いたら止める」「読み書きした命令を調べる」\
    を選んでください。それからゲームに戻って、動きそうな操作をします。";

fn describe(address: u32) -> String {
    format!("{address:08X} {}", names::describe(address).unwrap_or_default())
}

#[derive(Clone, Copy, PartialEq)]
enum Command {
    View,
    Add,
    SetCondition,
    ClearCondition,
    Clear,
    Remove,
    RemoveAll,
}

impl Command {
    fn name(self) -> &'static str {
        match self {
            Self::View => "この場所を見る",
            Self::Add => "命令のアドレスを打ち込んで加える",
            Self::SetCondition => "条件を付ける",
            Self::ClearCondition => "条件をなくす",
            Self::Clear => "記録を消してやり直す",
            Self::Remove => "この場所の記録をやめる",
            Self::RemoveAll => "全ての記録をやめる",
        }
    }
}

fn choose(selected: Option<Subject>) {
    let mut commands = Vec::new();
    commands.extend(selected.map(|_| Command::View));
    commands.push(Command::Add);
    if let Some(Subject::Execution(_, point)) = selected {
        commands.push(Command::SetCondition);
        commands.extend(point.condition().map(|_| Command::ClearCondition));
    }
    if selected.is_some() {
        commands.extend([Command::Clear, Command::Remove, Command::RemoveAll]);
    }
    let names: Vec<&str> = commands.iter().map(|command| command.name()).collect();
    let Some(choice) = Keyboard::new("その他").choose(&names) else { return };
    match (commands[choice], selected) {
        (Command::View, Some(subject)) => {
            viewer::open(subject.address(), View::guess(subject.address()));
        }
        (Command::Add, _) => {
            if let Some(address) = Keyboard::new("命令のアドレス").open_hex() {
                add(address, false);
            }
        }
        (Command::SetCondition, Some(Subject::Execution(_, point))) => {
            if let Some(condition) = type_condition() {
                point.set_condition(Some(condition));
            }
        }
        (Command::ClearCondition, Some(Subject::Execution(_, point))) => point.set_condition(None),
        (Command::Clear, Some(subject)) => clear(subject),
        (Command::Remove, Some(subject)) => subject.remove(),
        (Command::RemoveAll, _) => Subject::all().into_iter().for_each(Subject::remove),
        _ => {}
    }
}

fn type_condition() -> Option<Condition> {
    let register = Keyboard::new("値を確かめるレジスター").choose(&Registers::NAMES[..15])?;
    let value = Keyboard::new(format!("{} がこの値のとき", Registers::NAMES[register])).open_hex()?;
    Some(Condition { register, value })
}

fn clear(subject: Subject) {
    if let Some(record) = &mut points::records()[subject.record()] {
        record.clear();
    }
}

enum Row {
    Origin(Origin),
    Recent(Box<Snapshot>),
}

fn open_details(subject: Subject) {
    let Some(mut stage) = names::open_stage() else { return };
    let mut list = List::default();
    let read = || match &points::records()[subject.record()] {
        Some(record) => (rows(record), record.hits, record.others),
        None => (Vec::new(), 0, 0),
    };
    let (mut rows, mut hits, mut others) = read();
    loop {
        list.fit(rows.len());
        let input = stage.show(|top, bottom| {
            let theme = theme();
            let area = draw_frame(top, &format!("{}（{hits}回）", subject.title()), &[]);
            list.draw(top, area, rows.len(), |top, index, row| {
                const LABEL: usize = 48;
                let rest = Area { x: row.x + LABEL, width: row.width - LABEL, ..row };
                match &rows[index] {
                    Row::Origin(Origin { address, count, is_certain, .. }) => {
                        let (label, address) = subject.origin(*address);
                        let doubt = if *is_certain { "" } else { "？" };
                        top.text(row.x, row.y, LABEL, label, Color::Cyan);
                        let name = format!("{}{doubt}", describe(address));
                        top.text(rest.x, rest.y, rest.width - 60, &name, theme.text);
                        let count = format!("{count:>8}回");
                        top.text(rest.x + rest.width - 60, rest.y, 60, &count, theme.text);
                    }
                    Row::Recent(snapshot) => {
                        let Snapshot { number, origin, registers, .. } = &**snapshot;
                        const VALUE: usize = 54;
                        top.text(row.x, row.y, LABEL, &format!("{number}回目"), theme.hint);
                        let is_access = matches!(subject, Subject::Access(..));
                        let x = rest.x + if is_access { VALUE } else { 0 };
                        if is_access {
                            top.text(rest.x, rest.y, VALUE, &format!("{origin:08X}"), Color::Cyan);
                        }
                        let shown = &registers.r[..if is_access { 3 } else { 4 }];
                        let values: String = shown.iter().map(|value| format!("{value:08X} ")).collect();
                        top.text(x, rest.y, rest.right() - x, &values, theme.text);
                    }
                }
            });
            let buttons = [(Key::A, "見る"), (Key::X, "書き出す"), (Key::Y, "消す"), (Key::B, "戻る")];
            let area = draw_frame(bottom, "", &buttons);
            let note = match rows.get(list.selected) {
                None => "まだ1度も動いていません。ゲームに戻って、動きそうな操作をしてください。".into(),
                Some(Row::Origin(origin)) => {
                    let (_, address) = subject.origin(origin.address);
                    let mut note =
                        code::visible(address).map_or(String::new(), |word| disassemble(word, address));
                    if others > 0 {
                        note += &format!("\n他に、数えきれなかったものが{others}回分あります。");
                    }
                    note
                }
                Some(Row::Recent(_)) => {
                    let columns = match subject {
                        Subject::Execution(..) => "r0、r1、r2、r3",
                        Subject::Access(..) => "命令、r0、r1、r2",
                    };
                    format!("左から {columns} です。A で、全てのレジスターを見ます。")
                }
            };
            bottom.paragraph(area, &note, theme.text);
        });
        if stage.is_leaving(input) {
            return;
        }
        if input.is(Key::X) {
            export(subject, &rows, hits);
        } else if input.is(Key::Y) {
            clear(subject);
            (rows, hits, others) = read();
        } else if input.is(Key::A) {
            match rows.get_mut(list.selected) {
                Some(Row::Origin(origin)) => viewer::open(subject.origin(origin.address).1, View::Code),
                Some(Row::Recent(snapshot)) => {
                    let title = format!("{}　{}回目", subject.title(), snapshot.number);
                    registers::open(&title, &mut snapshot.registers, &snapshot.stack, false);
                }
                None => {}
            }
        } else {
            list.handle(input.key, rows.len());
        }
        if is_closing() {
            return;
        }
    }
}

fn rows(record: &Record) -> Vec<Row> {
    let origins = record.origins().into_iter().map(Row::Origin);
    origins.chain(record.recent().into_iter().map(Box::new).map(Row::Recent)).collect()
}

fn export(subject: Subject, rows: &[Row], hits: u32) {
    const FILE: &str = "Trace.txt";
    let mut text = format!("[{}] {hits}回　{}\n", subject.title(), DateTime::now());
    for row in rows {
        match row {
            Row::Origin(Origin { address, count, is_certain, .. }) => {
                let (label, address) = subject.origin(*address);
                let doubt = if *is_certain { "" } else { "（推測）" };
                text += &format!("{label} {}{doubt} {count}回\n", describe(address));
            }
            Row::Recent(snapshot) => {
                let Snapshot { number, origin, registers, stack } = &**snapshot;
                text += &format!("{number}回目");
                if let Subject::Access(..) = subject {
                    text += &format!(" 命令={origin:08X}");
                }
                for (index, name) in Registers::NAMES.iter().enumerate() {
                    text += &format!(" {name}={:08X}", registers.get(index));
                }
                text += &format!(" {}\n", registers::describe_flags(registers.cpsr));
                let fractions = registers.s.iter().enumerate().filter(|(_, value)| value.to_bits() != 0);
                for (index, value) in fractions {
                    text += &format!(" s{index}={value}");
                }
                text += "\n スタック";
                for word in stack {
                    text += &format!(" {word:08X}");
                }
                text.push('\n');
            }
        }
    }
    text.push('\n');
    MessageBox::show(if File::append(FILE, text) {
        format!("{FILE} に書き足しました。")
    } else {
        "SDカードに書けませんでした。".into()
    });
}
