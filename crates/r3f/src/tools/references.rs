use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use crate::arm::{Target, disassemble};
use crate::code;
use crate::controller::Key;
use crate::file::File;
use crate::process::{self, Masked, Process, game_code};
use crate::sys::svc::{self, ProcessInfo};
use crate::tools::names;
use crate::tools::viewer::{self, View};
use crate::ui::{List, MessageBox, draw_frame, is_closing, theme};

#[derive(Clone, Copy, PartialEq, Debug)]
enum How {
    Call,
    Jump,
    Load,
    Data,
}

impl How {
    fn name(self) -> &'static str {
        match self {
            Self::Call => "呼ぶ",
            Self::Jump => "飛ぶ",
            Self::Load => "使う",
            Self::Data => "表",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Reference {
    address: u32,
    how: How,
}

fn find_in_code(code: &[u32], start: u32, wanted: u32) -> impl Iterator<Item = Reference> {
    code.iter().zip((start..).step_by(4)).filter_map(move |(word, address)| {
        let may_refer = *word >> 25 & 7 == 0b101 || *word >> 16 & 0xF == 15;
        let target = if may_refer { Target::of(*word, address)? } else { return None };
        let how = match target {
            Target::Call(target) if target & !1 == wanted => How::Call,
            Target::Jump(target) if target == wanted => How::Jump,
            Target::Address(target) if target == wanted => How::Load,
            Target::Data(place) => {
                let index = place.wrapping_sub(start) as usize / 4;
                let is_wanted = place == wanted || code.get(index) == Some(&wanted);
                is_wanted.then_some(How::Load)?
            }
            _ => return None,
        };
        Some(Reference { address, how })
    })
}

pub fn data_ranges() -> [Range<u32>; 2] {
    let info = |kind| svc::process_info(kind).unwrap_or(0) as u32;
    let range = |address, size| {
        let start = info(address);
        start..start + info(size)
    };
    [
        range(ProcessInfo::ConstantAddress, ProcessInfo::ConstantSize),
        range(ProcessInfo::DataAddress, ProcessInfo::DataSize),
    ]
}

fn find(wanted: u32) -> Vec<Reference> {
    const LIMIT: usize = 5000;
    let mut found = Vec::new();
    if let Some((start, words)) = game_code() {
        found.extend(find_in_code(words, start, wanted).take(LIMIT));
        let hidden = code::hidden().into_iter();
        found.extend(hidden.flat_map(|(address, word)| find_in_code(&[word], address, wanted).next()));
        found.sort_unstable_by_key(|reference| reference.address);
    }
    for range in data_ranges() {
        let size = (range.end - range.start) as usize & !3;
        if size == 0 || !process::is_mapped(range.start, size) {
            continue;
        }
        let words = unsafe { core::slice::from_raw_parts(range.start as usize as *const u32, size / 4) };
        let matching = words.iter().zip(range.step_by(4)).filter(|(word, _)| **word == wanted);
        found.extend(matching.map(|(_, address)| Reference { address, how: How::Data }).take(LIMIT));
    }
    found
}

pub fn open(address: u32) {
    let found = find(address);
    if found.is_empty() {
        return MessageBox::show(
            "このアドレスを直接使っている命令や表は、見つかりませんでした。\n\n\
             計算で作ったアドレスや、ゲーム中に書き込まれたポインターは見つけられません。",
        );
    }
    let Some(mut stage) = names::open_stage() else { return };
    let mut list = List::default();
    loop {
        let input = stage.show(|top, bottom| {
            let theme = theme();
            let name = names::describe(address).unwrap_or_else(|| format!("{address:08X}"));
            let area = draw_frame(top, &format!("{name} を使う場所（{}）", found.len()), &[]);
            list.draw(top, area, found.len(), |top, index, row| {
                let Reference { address, how } = found[index];
                top.text(row.x, row.y, 24, how.name(), theme.hint);
                top.text(row.x + 30, row.y, 48, &format!("{address:08X}"), theme.text);
                let detail = names::describe(address).unwrap_or_else(|| match how {
                    How::Data => String::new(),
                    _ => code::visible(address).map_or(String::new(), |word| disassemble(word, address)),
                });
                top.text(row.x + 88, row.y, row.width - 88, &detail, theme.text);
            });
            let area = draw_frame(bottom, "", &[(Key::A, "見る"), (Key::B, "戻る")]);
            let selected = found[list.selected].address;
            if let Some(word) = Process::read32(selected) {
                bottom.paragraph(area, &disassemble(word, selected), theme.text);
            }
        });
        if stage.is_leaving(input) {
            return;
        }
        if input.is(Key::A) {
            let Reference { address, how } = found[list.selected];
            viewer::open(address, if how == How::Data { View::Words } else { View::Code });
            if is_closing() {
                return;
            }
        } else {
            list.handle(input.key, found.len());
        }
    }
}

fn saves_return_address(word: u32) -> bool {
    const LR: u32 = 1 << 14;
    const PUSH: u32 = 0xE92D_0000;
    const PUSH_ONLY_LR: u32 = 0xE52D_E004;
    (word & 0xFFFF_0000 == PUSH && word & LR != 0) || word == PUSH_ONLY_LR
}

pub fn function_start(address: u32) -> Option<u32> {
    let (start, code) = game_code()?;
    let index = (address.checked_sub(start)? / 4) as usize;
    let pushes = code.get(..=index)?.iter().rposition(|word| saves_return_address(*word));
    let found = pushes.map(|index| start + index as u32 * 4);
    found.max(names::start_of(address))
}

fn stable_part(word: u32, address: u32) -> Masked {
    let mask = match Target::of(word, address) {
        Some(Target::Jump(_) | Target::Call(_)) => 0xFF00_0000,
        Some(Target::Data(_)) if word >> 25 & 7 == 0b110 => 0xFFFF_FF00,
        Some(Target::Data(_) | Target::Address(_)) => 0xFFFF_F000,
        None => u32::MAX,
    };
    Masked { value: word & mask, mask }
}

fn write_pattern(pattern: &[Masked]) -> String {
    let words = pattern.iter().map(|Masked { value, mask }| {
        let digit = |shift: u32| match mask >> shift & 0xF {
            0xF => char::from_digit(value >> shift & 0xF, 16).unwrap_or('?').to_ascii_uppercase(),
            _ => '?',
        };
        (0..8).rev().map(|index| digit(index * 4)).collect::<String>()
    });
    words.collect::<Vec<_>>().join(" ")
}

fn pattern_for(code: &[u32], index: usize, address: u32) -> Option<Vec<Masked>> {
    const LONGEST: usize = 24;
    let words = code[index..].iter().take(LONGEST);
    let whole: Vec<Masked> =
        words.zip((address..).step_by(4)).map(|(word, address)| stable_part(*word, address)).collect();
    let is_match = |at: usize, length: usize| {
        let candidate = code.get(at + length).zip(whole.get(length));
        candidate.is_some_and(|(word, part)| word & part.mask == part.value)
    };
    let mut candidates: Vec<usize> =
        (0..code.len()).filter(|at| is_match(*at, 0) && is_match(*at, 1)).collect();
    for length in 2..=whole.len() {
        if candidates.len() == 1 {
            return Some(whole[..length].to_vec());
        }
        candidates.retain(|at| is_match(*at, length));
    }
    None
}

pub fn create_pattern(address: u32) {
    const FILE: &str = "Signatures.txt";
    let found = game_code().and_then(|(start, code)| {
        let index = (address.checked_sub(start)? / 4) as usize;
        if index < code.len() { pattern_for(code, index, address) } else { None }
    });
    let Some(pattern) = found.map(|pattern| write_pattern(&pattern)) else {
        return MessageBox::show(
            "この場所だけに一致する並びを作れませんでした。関数の先頭で試してください。",
        );
    };
    let name = names::describe(address).unwrap_or_default();
    let text = format!("// {address:08X} {name}\nProcess::find(\"{pattern}\")\n\n");
    let note = if File::append(FILE, text) {
        format!("{FILE} に書き足しました。")
    } else {
        "SDカードには書けませんでした。".into()
    };
    MessageBox::show(format!("{pattern}\n\n{note}"));
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: u32 = 0x0010_0000;
    const PUSH: u32 = 0xE92D_4010;
    const NOP: u32 = 0xE320_F000;

    fn found(code: &[u32], wanted: u32) -> Vec<(u32, How)> {
        find_in_code(code, START, wanted).map(|found| (found.address - START, found.how)).collect()
    }

    #[test]
    fn every_way_of_using_an_address_is_found() {
        let code = [0xEB00_0003, 0xEA00_0002, 0xE59F_0008, 0xE28F_1000, NOP, PUSH, START + 100];
        let expected = [(0, How::Call), (4, How::Jump), (12, How::Load)];
        assert_eq!(found(&code, START + 20), expected);
        assert_eq!(found(&code, START + 100), [(8, How::Load)], "定数として読み込む");
        assert_eq!(found(&code, START + 24), [(8, How::Load)], "定数そのものの場所");
        assert_eq!(found(&code, START + 4), []);
    }

    #[test]
    fn patterns_hide_what_moves_and_are_unique() {
        let code =
            [PUSH, 0xE1A0_4000, 0xEB00_0010, 0xE59F_1020, PUSH, 0xE1A0_4000, 0xEB00_0020, 0xE594_0008, NOP];
        let pattern = |index: usize| {
            pattern_for(&code, index, START + index as u32 * 4).map(|pattern| write_pattern(&pattern))
        };
        assert_eq!(pattern(0).unwrap(), "E92D4010 E1A04000 EB?????? E59F1???");
        assert_eq!(pattern(4).unwrap(), "E92D4010 E1A04000 EB?????? E5940008");
        assert_eq!(pattern_for(&[NOP; 40], 3, START), None);
    }
}
