use alloc::vec;
use alloc::vec::Vec;

use super::canvas::Area;
use super::color::Color;
use super::lcd::{Format, Framebuffer, HEIGHT, Panel};
use crate::file::File;

const CHUNK: usize = 32 * 1024;

#[derive(Clone, Copy, PartialEq, Debug)]
struct Header {
    width: usize,
    height: usize,
    is_top_down: bool,
    bytes_per_pixel: usize,
    pixels: u32,
    palette: u32,
}

const HEADER_SIZE: usize = 54;

impl Header {
    fn parse(bytes: &[u8; HEADER_SIZE]) -> Option<Self> {
        const UNCOMPRESSED: u32 = 0;
        const BIT_FIELDS: u32 = 3;
        const MAX_SIDE: u32 = 8192;

        let word = |at: usize| u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
        let (width, height) = (word(18), (word(22) as i32).unsigned_abs());
        let bits_per_pixel = word(28) & 0xFFFF;
        let is_supported = match bits_per_pixel {
            8 | 24 => word(30) == UNCOMPRESSED,
            32 => [UNCOMPRESSED, BIT_FIELDS].contains(&word(30)),
            _ => false,
        };
        let sides = 1..=MAX_SIDE;
        let is_valid = bytes.starts_with(b"BM") && sides.contains(&width) && sides.contains(&height);
        (is_valid && is_supported).then_some(Self {
            width: width as usize,
            height: height as usize,
            is_top_down: (word(22) as i32) < 0,
            bytes_per_pixel: bits_per_pixel as usize / 8,
            pixels: word(10),
            palette: 14_u32.wrapping_add(word(14)),
        })
    }

    fn stride(&self) -> usize {
        (self.width * self.bytes_per_pixel).next_multiple_of(4)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Scale {
    Cover,
    Contain,
}

pub(crate) fn load(
    path: &str,
    (width, height): (usize, usize),
    format: Format,
    scale: Scale,
) -> Option<Vec<u32>> {
    let file = File::open(path)?;
    let mut bytes = [0; HEADER_SIZE];
    file.read_at(0, &mut bytes)?;
    let header = Header::parse(&bytes)?;

    let mut palette = [0; 256 * 4];
    if header.bytes_per_pixel == 1 {
        file.read_at(header.palette, &mut palette)?;
    }
    let color = |pixel: &[u8]| {
        let pixel = if pixel.len() == 1 { &palette[usize::from(pixel[0]) * 4..] } else { pixel };
        Color::rgb(pixel[2], pixel[1], pixel[0])
    };

    let words = width * height * format.bytes_per_pixel() / 4;
    let mut picture = Vec::new();
    picture.try_reserve_exact(words).ok()?;
    picture.resize(words, 0);
    let mut rows = Rows { file, header, loaded: Vec::new(), first: 0 };
    let columns = Fit::new(scale, (header.width, header.height), (width, height));
    let lines = Fit { margin: Fit::margin(header.height, height, columns.step), ..columns };
    let black = Color::rgb(0, 0, 0);
    for y in 0..height {
        let row = lines.source(y, header.height).map(|y| rows.get(y).ok_or(())).transpose().ok()?;
        for x in 0..width {
            let pixel = row.zip(columns.source(x, header.width)).map(|(row, x)| {
                let size = header.bytes_per_pixel;
                color(&row[x * size..][..size])
            });
            let at = x * height + (height - 1 - y);
            put(&mut picture, at, format, pixel.unwrap_or(black));
        }
    }
    Some(picture)
}

fn put(picture: &mut [u32], at: usize, format: Format, color: Color) {
    let bytes =
        unsafe { core::slice::from_raw_parts_mut(picture.as_mut_ptr().cast::<u8>(), size_of_val(picture)) };
    let value = format.encode(color).to_le_bytes();
    match format.bytes_per_pixel() {
        2 => bytes[at * 2..at * 2 + 2].copy_from_slice(&value[..2]),
        3 => bytes[at * 3..at * 3 + 3].copy_from_slice(&value[..3]),
        _ => bytes[at * 4..at * 4 + 4].copy_from_slice(&value),
    }
}

struct Rows {
    file: File,
    header: Header,
    loaded: Vec<u8>,
    first: usize,
}

impl Rows {
    fn get(&mut self, y: usize) -> Option<&[u8]> {
        let (height, stride) = (self.header.height, self.header.stride());
        let index = if self.header.is_top_down { y } else { height - 1 - y };
        let count = (CHUNK / stride).max(1);
        let first = index / count * count;
        if self.loaded.is_empty() || first != self.first {
            let size = count.min(height - first) * stride;
            self.loaded.clear();
            self.loaded.try_reserve_exact(size).ok()?;
            self.loaded.resize(size, 0);
            let offset = self.header.pixels.checked_add((first * stride) as u32)?;
            let read = self.file.read_at(offset, &mut self.loaded)?;
            if read + 3 < size {
                return None;
            }
            self.first = first;
        }
        Some(&self.loaded[(index - first) * stride..][..stride])
    }
}

#[derive(Clone, Copy)]
struct Fit {
    step: isize,
    margin: isize,
}

impl Fit {
    const ONE: isize = 1 << 16;

    fn new(scale: Scale, source: (usize, usize), target: (usize, usize)) -> Self {
        let ratio = |source: usize, target: usize| source as isize * Self::ONE / target as isize;
        let (x, y) = (ratio(source.0, target.0), ratio(source.1, target.1));
        let step = match scale {
            Scale::Cover => x.min(y),
            Scale::Contain => x.max(y).max(Self::ONE),
        };
        Self { step, margin: Self::margin(source.0, target.0, step) }
    }

    fn margin(source: usize, target: usize, step: isize) -> isize {
        (source as isize * Self::ONE - target as isize * step) / 2
    }

    fn source(self, at: usize, size: usize) -> Option<usize> {
        let source = self.margin + at as isize * self.step + self.step / 2;
        usize::try_from(source.div_euclid(Self::ONE)).ok().filter(|source| *source < size)
    }
}

pub(crate) fn save_screen(path: &str, panel: Panel) -> bool {
    const ROWS: usize = 24;

    let Some(framebuffer) = Framebuffer::current(panel).map(Framebuffer::left_only) else { return false };
    let Some(file) = File::create(path) else { return false };
    let stride = (panel.width * 3).next_multiple_of(4);
    let mut offset = HEADER_SIZE as u32;
    let mut rows = vec![0; stride * ROWS];
    let mut is_written = file.write_at(0, &header_bytes(panel.width, HEIGHT));
    for top in (0..HEIGHT).step_by(ROWS).rev() {
        let region = framebuffer.region(Area::new(0, top, panel.width, ROWS));
        let Some(contents) = region.save() else { return false };
        for (x, column) in contents.chunks_exact(region.words_per_column()).enumerate() {
            for (y, row) in rows.chunks_exact_mut(stride).enumerate() {
                let color = region.format().decode(region.format().pixel(column, y));
                row[x * 3..][..3].copy_from_slice(&color.bits().to_le_bytes()[..3]);
            }
        }
        is_written = is_written && file.write_at(offset, &rows);
        offset += rows.len() as u32;
    }
    is_written
}

fn header_bytes(width: usize, height: usize) -> [u8; HEADER_SIZE] {
    const PIXELS_PER_METER: u32 = 2835;
    let size = ((width * 3).next_multiple_of(4) * height) as u32;
    let mut bytes = [0; HEADER_SIZE];
    bytes[..2].copy_from_slice(b"BM");
    let words = [
        (2, HEADER_SIZE as u32 + size),
        (10, HEADER_SIZE as u32),
        (14, 40),
        (18, width as u32),
        (22, height as u32),
        (26, 1 | 24 << 16),
        (34, size),
        (38, PIXELS_PER_METER),
        (42, PIXELS_PER_METER),
    ];
    for (at, word) in words {
        bytes[at..at + 4].copy_from_slice(&word.to_le_bytes());
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers_survive_a_round_trip() {
        let bytes = header_bytes(341, 200);
        let header = Header {
            width: 341,
            height: 200,
            is_top_down: false,
            bytes_per_pixel: 3,
            pixels: 54,
            palette: 54,
        };
        assert_eq!(Header::parse(&bytes), Some(header));
        assert_eq!(header.stride(), 1024);

        let changed = |at: usize, value: u8| {
            let mut bytes = bytes;
            bytes[at] = value;
            Header::parse(&bytes)
        };
        assert_eq!(changed(0, b'P'), None, "BMP ではない");
        assert_eq!(changed(28, 4), None, "16色は非対応");
        assert_eq!(changed(30, 1), None, "圧縮は非対応");
        assert_eq!(changed(21, 0x80), None, "大きすぎる");
        assert_eq!(changed(28, 32).unwrap().stride(), 341 * 4);
    }

    fn ends(scale: Scale, source: (usize, usize)) -> [Option<usize>; 4] {
        let (width, height) = (340, 200);
        let columns = Fit::new(scale, source, (width, height));
        let lines = Fit { margin: Fit::margin(source.1, height, columns.step), ..columns };
        let (x, y) = (|x| columns.source(x, source.0), |y| lines.source(y, source.1));
        [x(0), x(width - 1), y(0), y(height - 1)]
    }

    #[test]
    fn covering_pictures_leave_no_gap() {
        let ends = |source| ends(Scale::Cover, source).map(Option::unwrap);
        assert_eq!(ends((340, 200)), [0, 339, 0, 199]);
        assert_eq!(ends((680, 400)), [1, 679, 1, 399]);
        assert_eq!(ends((680, 200)), [170, 509, 0, 199], "左右を切り落とす");
        assert_eq!(ends((340, 600)), [0, 339, 200, 399], "上下を切り落とす");
        assert_eq!(ends((1, 1)), [0, 0, 0, 0]);
        assert_eq!(ends((8192, 8192))[1], 8179);
    }

    #[test]
    fn contained_pictures_are_shown_whole() {
        let ends = |source| ends(Scale::Contain, source);
        assert_eq!(ends((340, 200)), [Some(0), Some(339), Some(0), Some(199)]);
        assert_eq!(ends((680, 200)), [Some(1), Some(679), None, None], "上下が余る");
        assert_eq!(ends((340, 400)), [None, None, Some(1), Some(399)], "左右が余る");
        assert_eq!(ends((100, 80)), [None; 4], "小さい画像は、そのままの大きさ");
        let fit = Fit::new(Scale::Contain, (100, 80), (340, 200));
        assert_eq!(
            [fit.source(119, 100), fit.source(120, 100), fit.source(219, 100)],
            [None, Some(0), Some(99)]
        );
    }

    #[test]
    fn pixels_are_packed_like_the_screen() {
        for format in [Format::Rgba8, Format::Rgb8, Format::Rgb565] {
            let mut picture = vec![0; format.bytes_per_pixel()];
            let colors = [Color::Red, Color::Green, Color::Blue, Color::White];
            colors.iter().enumerate().for_each(|(at, color)| put(&mut picture, at, format, *color));
            let bytes: Vec<u8> = picture.iter().flat_map(|word| word.to_le_bytes()).collect();
            let size = format.bytes_per_pixel();
            for (pixel, color) in bytes.chunks_exact(size).zip(colors) {
                assert_eq!(pixel, &format.encode(color).to_le_bytes()[..size], "{format:?}");
            }
        }
    }
}
