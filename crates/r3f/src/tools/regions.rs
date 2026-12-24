use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use crate::sys::svc;
use crate::ui::{Keyboard, MessageBox};

const PAGE: u32 = 0x1000;

#[derive(Clone, PartialEq, Debug)]
pub enum Place {
    All,
    Only(Range<u32>),
}

impl Place {
    pub fn choose(title: &'static str, regions: &[Range<u32>]) -> Option<Self> {
        let names: Vec<String> = regions.iter().map(describe).collect();
        let mut options = alloc::vec!["全て", "アドレスを打ち込む"];
        options.extend(names.iter().map(String::as_str));
        match Keyboard::new(title).choose(&options)? {
            0 => Some(Self::All),
            1 => {
                let start = Keyboard::new("最初のアドレス").open_hex()?;
                let end = Keyboard::new("最後のアドレス").open_hex()?;
                if start >= end {
                    MessageBox::show("最後のアドレスは、最初のアドレスより大きくしてください。");
                    return None;
                }
                Some(Self::Only(start..end))
            }
            choice => Some(Self::Only(regions[choice - 2].clone())),
        }
    }

    pub fn describe(&self) -> String {
        match self {
            Self::All => "全て".into(),
            Self::Only(Range { start, end }) => format!("{start:08X}〜{end:08X}"),
        }
    }

    pub fn select(&self, regions: Vec<Range<u32>>) -> Vec<Range<u32>> {
        let Self::Only(limit) = self else { return regions };
        let overlap = |region: Range<u32>| region.start.max(limit.start)..region.end.min(limit.end);
        regions.into_iter().map(overlap).filter(|range| !range.is_empty()).collect()
    }
}

pub fn whole_pages(range: Range<u32>) -> Range<u32> {
    range.start & !(PAGE - 1)..range.end.next_multiple_of(PAGE)
}

fn describe(range: &Range<u32>) -> String {
    let Range { start, end } = range;
    let name = match start {
        0..0x0800_0000 => "プログラム",
        0x0800_0000..0x0E00_0000 => "ヒープ",
        0x0E00_0000..0x1000_0000 => "スタック",
        _ => "リニアヒープ",
    };
    format!("{start:08X}〜{end:08X} {name}（{}KB）", (end - start) / 1024)
}

pub fn choose(title: &'static str) -> Option<u32> {
    let regions = all();
    let names: Vec<String> = regions.iter().map(describe).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    Keyboard::new(title).choose(&names).map(|choice| regions[choice].start)
}

pub fn writable() -> Vec<Range<u32>> {
    const WRITE: u32 = 2;
    list(|region| region.permissions & WRITE != 0)
}

pub fn all() -> Vec<Range<u32>> {
    const READ: u32 = 1;
    list(|region| region.permissions & READ != 0)
}

fn list(selects: impl Fn(&svc::MemoryRegion) -> bool) -> Vec<Range<u32>> {
    const PLACES: [Range<u32>; 4] = [
        0x0010_0000..0x0600_0000,
        0x0800_0000..0x1000_0000,
        0x1400_0000..0x1C00_0000,
        0x3000_0000..0x4000_0000,
    ];
    const UNUSED: Range<u32> = 0..2;

    let mut regions: Vec<Range<u32>> = Vec::new();
    for place in PLACES {
        let mut address = place.start;
        while address < place.end {
            let Ok(region) = svc::query_memory(address) else { break };
            let end = region.address.saturating_add(region.size).min(place.end);
            if end <= address {
                break;
            }
            if !UNUSED.contains(&region.state) && selects(&region) {
                match regions.last_mut() {
                    Some(last) if last.end == address => last.end = end,
                    _ => regions.push(address..end),
                }
            }
            address = end;
        }
    }
    regions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_chosen_part_is_selected() {
        let regions = vec![0x10_0000..0x10_4000, 0x0800_0000..0x0801_0000];
        assert_eq!(Place::All.select(regions.clone()), regions);
        let select = |range| Place::Only(range).select(regions.clone());
        let inside = 0x0800_1234..0x0800_1238;
        assert_eq!(select(inside.clone()), core::slice::from_ref(&inside));
        assert_eq!(select(0x10_3000..0x0800_0010), [0x10_3000..0x10_4000, 0x0800_0000..0x0800_0010]);
        assert_eq!(select(0x0801_0000..0x0900_0000), []);
    }

    #[test]
    fn searches_use_whole_pages() {
        assert_eq!(whole_pages(0x0800_1234..0x0800_1238), 0x0800_1000..0x0800_2000);
        assert_eq!(whole_pages(0x0800_1000..0x0800_2000), 0x0800_1000..0x0800_2000);
    }
}
