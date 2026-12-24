pub(crate) const LINE_HEIGHT: usize = 12;

const HALF_WIDTH: usize = 6;
const FULL_WIDTH: usize = 12;
const HALF_BYTES: usize = HALF_WIDTH * LINE_HEIGHT / 8;
const FULL_BYTES: usize = FULL_WIDTH * LINE_HEIGHT / 8;

static HALF: &[u8] = include_bytes!("../../assets/half.bin");
static FULL: &[u8] = include_bytes!("../../assets/full.bin");

#[derive(Clone, Copy)]
pub(crate) struct Glyph {
    bits: &'static [u8],
    pub width: usize,
}

impl Glyph {
    pub fn of(character: char) -> Self {
        half(character)
            .or_else(|| full(character))
            .or_else(|| half('?'))
            .unwrap_or(Self { bits: &[], width: 0 })
    }

    pub fn columns(self) -> impl Iterator<Item = u16> {
        (0..self.width).map(move |column| {
            let first_bit = column * LINE_HEIGHT;
            let at = first_bit / 8;
            let pair = u16::from_le_bytes([self.bits[at], self.bits[at + 1]]);
            pair >> (first_bit % 8) & 0xFFF
        })
    }
}

fn half(character: char) -> Option<Glyph> {
    const ASCII_COUNT: usize = 0x7F - 0x20;
    let index = match character {
        ' '..='~' => character as usize - 0x20,
        '｡'..='ﾟ' => character as usize - 0xFF61 + ASCII_COUNT,
        _ => return None,
    };
    let bits = HALF.get(index * HALF_BYTES..)?.get(..HALF_BYTES)?;
    Some(Glyph { bits, width: HALF_WIDTH })
}

fn full(character: char) -> Option<Glyph> {
    let wanted = u16::try_from(character as u32).ok()?;
    let word = |index: usize| u16::from_le_bytes([FULL[index * 2], FULL[index * 2 + 1]]);
    let count = word(0) as usize;

    let (mut low, mut high) = (0, count);
    while low < high {
        let middle = (low + high) / 2;
        match word(1 + middle).cmp(&wanted) {
            core::cmp::Ordering::Less => low = middle + 1,
            core::cmp::Ordering::Greater => high = middle,
            core::cmp::Ordering::Equal => {
                let start = (1 + count) * 2 + middle * FULL_BYTES;
                return Some(Glyph { bits: &FULL[start..start + FULL_BYTES], width: FULL_WIDTH });
            }
        }
    }
    None
}

pub fn text_width(text: &str) -> usize {
    text.chars().map(|character| Glyph::of(character).width).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(character: char) -> Vec<String> {
        let columns: Vec<u16> = Glyph::of(character).columns().collect();
        (0..LINE_HEIGHT)
            .rev()
            .map(|row| columns.iter().map(|bits| if bits >> row & 1 != 0 { '#' } else { '.' }).collect())
            .collect()
    }

    #[test]
    fn glyphs_are_upright_and_not_mirrored() {
        let picture = picture('L');
        let ink: Vec<&String> = picture.iter().filter(|row| row.contains('#')).collect();
        assert!(ink.first().unwrap().starts_with("#.") || ink.first().unwrap().starts_with(".#."));
        assert!(ink.last().unwrap().contains("####"));
    }

    #[test]
    fn widths_follow_the_character_kind() {
        assert_eq!(text_width("A"), 6);
        assert_eq!(text_width("ｱ"), 6);
        assert_eq!(text_width("漢字A"), 30);
    }

    #[test]
    fn missing_characters_become_a_question_mark() {
        assert_eq!(picture('\u{1F600}'), picture('?'));
    }

    #[test]
    fn both_unicode_spellings_of_symbols_exist() {
        for (standard, windows) in [('〜', '～'), ('−', '－')] {
            assert_eq!(picture(standard), picture(windows));
            assert_ne!(picture(standard), picture('?'));
        }
    }
}
