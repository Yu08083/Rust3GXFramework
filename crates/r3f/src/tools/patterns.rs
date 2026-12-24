use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use super::progress::Progress;
use super::regions;
use super::viewer::{self, View};
use crate::controller::Key;
use crate::process::Process;
use crate::tools::names;
use crate::ui::{Keyboard, List, MessageBox, Stage, draw_frame, is_closing, theme};

#[derive(Clone, Copy, PartialEq)]
enum Form {
    Utf8,
    Utf16,
    Bytes,
}

const FORMS: [Form; 3] = [Form::Utf16, Form::Utf8, Form::Bytes];
const FORM_NAMES: [&str; 3] = [
    "文字（UTF-16。日本語のゲームに多い）",
    "文字（UTF-8 や半角の英数字）",
    "バイト列（? はどの数字にも一致）",
];

#[derive(Clone, Copy, PartialEq, Debug)]
struct Masked {
    value: u8,
    mask: u8,
}

const LIMIT: usize = 1000;

pub fn open() {
    let Some(form) = Keyboard::new("何を探しますか").choose(&FORM_NAMES).map(|choice| FORMS[choice])
    else {
        return;
    };
    let keyboard = Keyboard::new("探すもの");
    let exact = |bytes: Vec<u8>| bytes.into_iter().map(|value| Masked { value, mask: 0xFF }).collect();
    let pattern: Option<Vec<Masked>> = match form {
        Form::Utf8 => keyboard.open_text().map(|text| exact(text.into_bytes())),
        Form::Utf16 => {
            keyboard.open_text().map(|text| exact(text.encode_utf16().flat_map(u16::to_le_bytes).collect()))
        }
        Form::Bytes => keyboard.max_length(48).open_pattern("2桁で1バイト", parse),
    };
    let Some(pattern) = pattern.filter(|pattern| !pattern.is_empty()) else { return };

    let Some(mut stage) = Stage::open() else { return };
    let mut progress = Progress::new(&mut stage, "探しています");
    let found = search(&pattern, |done, total| progress.update(done, total));
    if !found.is_empty() {
        show(&found, form);
    } else if !progress.is_cancelled {
        MessageBox::show("見つかりませんでした。");
    }
}

fn parse(text: &str) -> Option<Vec<Masked>> {
    let digits: Vec<(u8, u8)> = text
        .chars()
        .filter(|character| *character != ' ')
        .map(
            |character| {
                if character == '?' { Some((0, 0)) } else { Some((character.to_digit(16)? as u8, 0xF)) }
            },
        )
        .collect::<Option<_>>()?;
    let (pairs, rest) = digits.as_chunks();
    let pattern: Vec<Masked> = pairs
        .iter()
        .map(|[high, low]| Masked { value: high.0 << 4 | low.0, mask: high.1 << 4 | low.1 })
        .collect();
    (rest.is_empty() && pattern.iter().any(|byte| byte.mask != 0)).then_some(pattern)
}

fn search(pattern: &[Masked], mut goes_on: impl FnMut(u32, u32) -> bool) -> Vec<u32> {
    const CHUNK: u32 = 0x1_0000;
    let regions = regions::all();
    let total = regions.iter().map(|range| range.end - range.start).sum();
    let (mut found, mut done) = (Vec::new(), 0);
    for Range { start, end } in regions {
        for address in (start..end).step_by(CHUNK as usize) {
            let size = (CHUNK + pattern.len() as u32 - 1).min(end - address);
            let bytes = unsafe { core::slice::from_raw_parts(address as usize as *const u8, size as usize) };
            found.extend(
                matches(pattern, bytes).map(|index| address + index as u32).take(LIMIT - found.len()),
            );
            done += CHUNK.min(end - address);
            if found.len() == LIMIT || !goes_on(done, total) {
                return found;
            }
        }
    }
    found
}

fn matches<'a>(pattern: &'a [Masked], bytes: &'a [u8]) -> impl Iterator<Item = usize> + 'a {
    let is_rare = |byte: &Masked| byte.mask == 0xFF && byte.value != 0;
    let anchor = pattern.iter().position(is_rare).or_else(|| pattern.iter().position(|byte| byte.mask != 0));
    let anchor = anchor.unwrap_or(0);
    let Masked { value, mask } = pattern[anchor];
    let is_match =
        |window: &[u8]| pattern.iter().zip(window).all(|(wanted, byte)| byte & wanted.mask == wanted.value);
    let windows = bytes.windows(pattern.len()).enumerate();
    windows
        .filter(move |(_, window)| window[anchor] & mask == value && is_match(window))
        .map(|(index, _)| index)
}

fn preview(address: u32, form: Form) -> String {
    let text = match form {
        Form::Utf8 => Process::read_utf8(address, 32),
        Form::Utf16 => Process::read_utf16(address, 20),
        Form::Bytes => Process::read_bytes(address, 12)
            .map(|bytes| bytes.iter().map(|byte| format!("{byte:02X} ")).collect()),
    };
    text.unwrap_or_default().replace(char::is_control, " ")
}

fn show(found: &[u32], form: Form) {
    let Some(mut stage) = names::open_stage() else { return };
    let mut list = List::default();
    loop {
        let input = stage.show(|top, bottom| {
            let theme = theme();
            let more = if found.len() == LIMIT { "以上" } else { "" };
            let area = draw_frame(top, &format!("{}か所{more}", found.len()), &[]);
            list.draw(top, area, found.len(), |top, index, row| {
                const ADDRESS: usize = 56;
                let address = found[index];
                top.text(row.x, row.y, ADDRESS, &format!("{address:08X}"), theme.hint);
                top.text(row.x + ADDRESS, row.y, row.width - ADDRESS, &preview(address, form), theme.text);
            });
            let area = draw_frame(bottom, "", &[(Key::A, "見る"), (Key::B, "戻る")]);
            bottom.paragraph(area, &names::describe(found[list.selected]).unwrap_or_default(), theme.text);
        });
        if stage.is_leaving(input) {
            return;
        }
        if input.is(Key::A) {
            viewer::open(found[list.selected], View::Bytes);
        } else {
            list.handle(input.key, found.len());
        }
        if is_closing() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn positions(pattern: &str, bytes: &[u8]) -> Vec<usize> {
        matches(&parse(pattern).unwrap(), bytes).collect()
    }

    #[test]
    fn bytes_are_found_with_unknown_digits() {
        let bytes = [0, 0x12, 0x34, 0x12, 0x35, 0, 0x12, 0x44];
        assert_eq!(positions("12 34", &bytes), [1]);
        assert_eq!(positions("123?", &bytes), [1, 3]);
        assert_eq!(positions("12?4", &bytes), [1, 6]);
        assert_eq!(positions("00", &bytes), [0, 5]);
        assert_eq!(positions("??12", &bytes), [0, 2, 5]);
        assert_eq!(positions("1234123500124400", &bytes), []);
    }

    #[test]
    fn unclear_patterns_are_rejected() {
        for wrong in ["", "1", "123", "????", "1G"] {
            assert_eq!(parse(wrong), None, "{wrong}");
        }
    }
}
