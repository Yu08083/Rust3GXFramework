use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::machine::Line;

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Section {
    pub name: String,
    pub note: String,
    pub lines: Vec<Line>,
    pub comments: Vec<String>,
}

pub fn parse(text: &str) -> Vec<Section> {
    let mut sections: Vec<Section> = Vec::new();
    let mut comments = Vec::new();
    let mut is_note = false;
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if is_note || line.starts_with('{') {
            let (content, is_end) = match line.strip_suffix('}') {
                Some(content) => (content, true),
                None => (line, false),
            };
            if let Some(section) = sections.last_mut() {
                if !section.note.is_empty() {
                    section.note.push('\n');
                }
                section.note.push_str(content.strip_prefix('{').unwrap_or(content).trim());
            }
            is_note = !is_end;
        } else if line.starts_with('#') {
            comments.push(line.into());
        } else if let Some(line) = parse_line(line) {
            if let Some(section) = sections.last_mut() {
                section.lines.push(line);
            }
        } else {
            let name = line.strip_prefix('[').and_then(|name| name.strip_suffix(']')).unwrap_or(line);
            let comments = core::mem::take(&mut comments);
            sections.push(Section { name: name.trim().into(), comments, ..Section::default() });
        }
    }
    if !comments.is_empty() {
        sections.push(Section { comments, ..Section::default() });
    }
    sections
}

pub fn parse_line(line: &str) -> Option<Line> {
    let mut words = line.split_whitespace();
    let mut word = || {
        let word = words.next().filter(|word| word.len() == 8)?;
        word.bytes().all(|byte| byte.is_ascii_hexdigit()).then(|| u32::from_str_radix(word, 16).ok())?
    };
    let line = [word()?, word()?];
    words.next().is_none().then_some(line)
}

pub fn write<'a>(sections: impl Iterator<Item = &'a Section>) -> String {
    let mut text = String::new();
    for section in sections {
        for comment in &section.comments {
            text.push_str(comment);
            text.push('\n');
        }
        if section.name.is_empty() {
            continue;
        }
        text.push_str(&format!("[{}]\n", section.name));
        if !section.note.is_empty() {
            text.push_str(&format!("{{{}}}\n", section.note));
        }
        for [first, second] in &section.lines {
            text.push_str(&format!("{first:08X} {second:08X}\n"));
        }
        text.push('\n');
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_read_and_written_back() {
        let text = "# 使う前にセーブしてください\n[所持金]\n{最大にします。\n戻せません。}\n08301234 05F5E0FF\nd2000000 00000000\n\n\
                    Infinite HP\r\n08300000   000003E7\n#最後のメモ\n";
        let sections = parse(text);
        assert_eq!(sections.len(), 3);
        assert_eq!((&*sections[0].name, &*sections[0].note), ("所持金", "最大にします。\n戻せません。"));
        assert_eq!(sections[0].lines, [[0x0830_1234, 0x05F5_E0FF], [0xD200_0000, 0]]);
        assert_eq!((&*sections[1].name, sections[1].lines.len()), ("Infinite HP", 1));
        assert_eq!(sections[2].comments, ["#最後のメモ"]);

        let written = write(sections.iter());
        assert_eq!(parse(&written), sections);
        assert!(
            written.starts_with(
                "# 使う前にセーブしてください\n[所持金]\n{最大にします。\n戻せません。}\n08301234"
            )
        );
    }

    #[test]
    fn only_complete_lines_are_codes() {
        assert_eq!(parse_line("0830ABcd 00000001"), Some([0x0830_ABCD, 1]));
        for line in
            ["0830ABCD", "0830ABC 00000001", "0830ABCG 00000001", "0830ABCD 00000001 0", "+830ABCD 00000001"]
        {
            assert_eq!(parse_line(line), None, "{line}");
        }
        assert_eq!(
            parse("08300000 00000001\n[名前]\n"),
            [Section { name: "名前".into(), ..Section::default() }]
        );
        assert_eq!(parse(""), []);
    }
}
