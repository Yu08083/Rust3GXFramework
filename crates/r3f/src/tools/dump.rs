use alloc::format;
use alloc::vec::Vec;
use core::ops::Range;

use super::progress::Progress;
use super::regions::{self, Place};
use crate::file::File;
use crate::ui::{MessageBox, Stage};

pub fn open() {
    let Some(mut stage) = Stage::open() else { return };
    let regions = regions::all();
    let Some(place) = Place::choose("書き出す範囲", &regions) else { return };
    let ranges = place.select(regions);
    if ranges.is_empty() {
        return MessageBox::show("ここにはメモリがありません。");
    }
    let mut progress = Progress::new(&mut stage, "書き出しています");
    match dump(&ranges, |done, total| progress.update(done, total)) {
        Some(true) => {
            MessageBox::show(format!("Dumps フォルダーに、{}個のファイルを書き出しました。", ranges.len()))
        }
        Some(false) => {}
        None => MessageBox::show("SDカードに書けませんでした。空き容量を確かめてください。"),
    }
}

fn dump(ranges: &[Range<u32>], mut goes_on: impl FnMut(u32, u32) -> bool) -> Option<bool> {
    const CHUNK: usize = 64 * 1024;
    let mut buffer = Vec::new();
    buffer.try_reserve_exact(CHUNK).ok()?;
    let total = ranges.iter().map(|range| range.end - range.start).sum();
    let mut done = 0;
    for range in ranges {
        let file = File::create(&format!("Dumps/{:08X}-{:08X}.bin", range.start, range.end))?;
        for address in range.clone().step_by(CHUNK) {
            let size = CHUNK.min((range.end - address) as usize);
            let content = unsafe { core::slice::from_raw_parts(address as usize as *const u8, size) };
            buffer.clear();
            buffer.extend_from_slice(content);
            if !file.write_at(address - range.start, &buffer) {
                return None;
            }
            done += size as u32;
            if !goes_on(done, total) {
                return Some(false);
            }
        }
    }
    Some(true)
}
