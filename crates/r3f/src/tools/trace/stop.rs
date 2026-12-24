use alloc::format;
use alloc::string::String;

use super::access;
use super::points::{self, Crash, StepError};
use super::registers::{self, describe_flags, is_call, read_stack};
use crate::arm::{Registers, next, passes};
use crate::code;
use crate::controller::Key;
use crate::exception::FaultKind;
use crate::gfx::{Area, Canvas, Color, LINE_HEIGHT};
use crate::osd::OSD;
use crate::pause;
use crate::process::Process;
use crate::tools::names;
use crate::tools::viewer::{View, Viewer};
use crate::ui::{MessageBox, draw_frame, is_closing, keep_open, theme};

pub fn open() {
    points::finish_step();
    let Some(mut stage) = names::open_stage() else { return points::resume() };
    let Some(mut current) = points::stopped() else { return };
    let mut previous = current;
    let mut crashed = points::crash().map(|_| current);
    let mut viewer = Viewer::new(current.pc, View::Code);
    loop {
        let input = stage.show(|top, bottom| {
            viewer.draw_top(top);
            draw_registers(bottom, &current, &previous);
        });
        if stage.is_leaving(input) {
            if !is_closing() && viewer.go_back() {
                continue;
            }
            if crashed == Some(current) {
                if !MessageBox::yes_no(GIVE_UP) {
                    keep_open();
                    continue;
                }
                access::give_up();
            }
            return points::resume();
        }
        if input.is(Key::R) {
            step(&current, false);
        } else if input.is(Key::L) {
            step(&current, true);
        } else if input.is(Key::Start) {
            let stack = read_stack(current.sp);
            registers::open("レジスター", &mut current, &stack, true);
            points::set_stopped(&current);
        } else {
            viewer.handle(input);
        }
        if is_closing() {
            return points::resume();
        }
        let Some(now) = points::stopped() else {
            OSD::notify("そこに着いたら、また止まります");
            return;
        };
        if now.pc != current.pc || now.sp != current.sp {
            previous = current;
            viewer.show(now.pc, View::Code);
            crashed = points::crash().map(|_| now);
        }
        current = now;
    }
}

const GIVE_UP: &str = "このまま続けると、また同じエラーになります。\n\n\
    「いいえ」で戻って、レジスターの値や、pc（次に実行する命令）を変えると、続けられるかもしれません。\n\n\
    ゲームを終わらせますか？";

fn step(registers: &Registers, enters: bool) {
    let Some(word) = code::visible(registers.pc) else { return };
    let skips = !enters && is_call(word, registers.pc);
    let target = if skips { Some(registers.pc + 4) } else { next(word, registers, Process::read32) };
    match target {
        Some(address) if address & 1 != 0 => {
            MessageBox::show("Thumb 命令の関数には入れません。R なら、戻ってくるまで進めます。");
        }
        Some(address) => advance(address),
        None => MessageBox::show("次に進む場所がわかりません。レジスターの値を確かめてください。"),
    }
}

pub fn advance(address: u32) {
    const PATIENCE: u32 = 300;
    match points::resume_until(address) {
        Ok(()) if pause::run_until(PATIENCE, || points::stopped().is_some()) => points::finish_step(),
        Ok(()) => {}
        Err(StepError::TooClose) => MessageBox::show(
            "止まっている場所に近すぎるので、ここでは止められません。\n\n\
             2つ以上先の命令を選んで、X の「ここまで進める」を使ってください。",
        ),
        Err(StepError::Hook(error)) => {
            MessageBox::show(format!("{address:08X} で止められません。\n{error}"));
        }
    }
}

fn draw_registers(canvas: &mut Canvas, current: &Registers, previous: &Registers) {
    const COLUMNS: usize = 3;
    const ROW_HEIGHT: usize = LINE_HEIGHT + 3;
    let theme = theme();
    let buttons = [
        (Key::R, "1つ進む"),
        (Key::L, "中へ進む"),
        (Key::Start, "レジスター"),
        (Key::Y, "先へ"),
        (Key::X, "その他"),
        (Key::B, "続ける"),
    ];
    let place = names::describe(current.pc).unwrap_or_default();
    let area = draw_frame(canvas, &format!("停止中 {:08X} {place}", current.pc), &buttons);
    let width = area.width / COLUMNS;
    let mut draw = |index: usize, name: &str, value: &str, is_changed: bool| {
        let (column, row) = (index % COLUMNS, index / COLUMNS);
        let (x, y) = (area.x + column * width, area.y + row * ROW_HEIGHT);
        const VALUE: usize = 28;
        canvas.text(x, y, VALUE, name, theme.hint);
        let color = if is_changed { Color::Yellow } else { theme.text };
        canvas.text(x + VALUE, y, width - VALUE, value, color);
    };
    for (index, name) in Registers::NAMES.into_iter().enumerate() {
        let (value, old) = (current.get(index), previous.get(index));
        draw(index, name, &format!("{value:08X}"), value != old);
    }
    let flags = describe_flags(current.cpsr);
    draw(Registers::NAMES.len(), "NZCV", &flags, flags != describe_flags(previous.cpsr));

    let line = Area { y: area.y + ROW_HEIGHT * 6 + 4, height: LINE_HEIGHT * 2, ..area };
    if let Some(crash) = points::crash() {
        return canvas.paragraph(line, &describe_crash(crash), Color::Red);
    }
    let note = code::visible(current.pc).map_or(String::new(), |word| explain(word, current));
    canvas.paragraph(line, &note, theme.text);
}

fn describe_crash(Crash { kind, address }: Crash) -> String {
    match kind {
        FaultKind::Execute => format!("エラー　{address:08X} には命令がありません。"),
        FaultKind::Read => format!("エラー　{address:08X} を読めません。"),
        FaultKind::Write => format!("エラー　{address:08X} に書けません。"),
        FaultKind::Undefined => "エラー　命令として正しくない内容です。".into(),
        FaultKind::Fraction => "エラー　小数の計算に失敗しました。".into(),
    }
}

fn explain(word: u32, registers: &Registers) -> String {
    if !passes(word, registers.cpsr) {
        return "条件に合わないので、この命令は実行されません。".into();
    }
    match next(word, registers, Process::read32) {
        Some(address) if address != registers.pc.wrapping_add(4) => {
            let name = names::describe(address & !1).unwrap_or_default();
            format!("次は {address:08X} {name}")
        }
        _ => String::new(),
    }
}
