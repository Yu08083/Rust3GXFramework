use alloc::vec::Vec;
use core::fmt;
use core::ops::Range;

use super::canvas::{Area, Canvas};
use super::color::Color;
use crate::sync::Local;
use crate::sys::emulator::{Display, Picture};
use crate::sys::{is_emulator, physical};

pub(crate) const HEIGHT: usize = 240;

#[derive(Clone, Copy)]
pub(crate) struct Panel {
    pub width: usize,
    controller: u32,
    fill: u32,
    is_top: bool,
}

pub(crate) const TOP: Panel = Panel { width: 400, controller: 0x1040_0400, fill: 0x1020_2204, is_top: true };
pub(crate) const BOTTOM: Panel =
    Panel { width: 320, controller: 0x1040_0500, fill: 0x1020_2A04, is_top: false };

impl Panel {
    fn register(self, offset: u32) -> u32 {
        let register = physical(self.controller + offset) as *const u32;
        unsafe { register.read_volatile() }
    }

    pub fn set_fill(self, value: u32) -> u32 {
        if is_emulator() {
            return 0;
        }
        let register = physical(self.fill) as *mut u32;
        unsafe {
            let original = register.read_volatile();
            register.write_volatile(value);
            original
        }
    }
}

pub(crate) struct Registers;

impl fmt::Display for Registers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if is_emulator() {
            return write!(f, "\n{:X?}\n{:X?}", picture(TOP), picture(BOTTOM));
        }
        for (name, panel) in [("top", TOP), ("bottom", BOTTOM)] {
            write!(f, "\n{name}")?;
            for offset in [0x70, 0x90, 0x78, 0x68, 0x6C, 0x94, 0x98] {
                write!(f, " {:X}", panel.register(offset))?;
            }
        }
        Ok(())
    }
}

pub(crate) const TICKS_PER_UPDATE: u32 = 4_481_136;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Scan {
    line: u32,
    total: u32,
    interrupt: u32,
}

impl Scan {
    pub fn current() -> Option<Self> {
        if is_emulator() {
            return None;
        }
        let scan = Self {
            line: TOP.register(0x54),
            total: TOP.register(0x24) + 1,
            interrupt: TOP.register(0x40) & 0xFFFF,
        };
        (scan.line < scan.total && scan.interrupt < scan.total).then_some(scan)
    }

    pub fn ticks_until_update(self, delay: u32, at_least: u32) -> u32 {
        let lines = (self.interrupt + self.total - self.line) % self.total;
        let ticks = lines * (TICKS_PER_UPDATE / self.total) + delay;
        match ticks.checked_sub(TICKS_PER_UPDATE) {
            Some(ticks) if ticks >= at_least => ticks,
            _ if ticks < at_least => ticks + TICKS_PER_UPDATE,
            _ => ticks,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Format {
    Rgba8,
    Rgb8,
    Rgb565,
    Rgb5a1,
    Rgba4,
}

impl Format {
    fn from_register(value: u32) -> Option<Self> {
        Some(match value & 7 {
            0 => Self::Rgba8,
            1 => Self::Rgb8,
            2 => Self::Rgb565,
            3 => Self::Rgb5a1,
            4 => Self::Rgba4,
            _ => return None,
        })
    }

    pub fn bytes_per_pixel(self) -> usize {
        match self {
            Self::Rgba8 => 4,
            Self::Rgb8 => 3,
            Self::Rgb565 | Self::Rgb5a1 | Self::Rgba4 => 2,
        }
    }

    pub fn encode(self, color: Color) -> u32 {
        let rgb = color.bits();
        let red = |bits: u32| rgb >> (24 - bits) & ((1 << bits) - 1);
        let green = |bits: u32| rgb >> (16 - bits) & ((1 << bits) - 1);
        let blue = |bits: u32| rgb >> (8 - bits) & ((1 << bits) - 1);
        match self {
            Self::Rgba8 => rgb << 8 | 0xFF,
            Self::Rgb8 => rgb,
            Self::Rgb565 => red(5) << 11 | green(6) << 5 | blue(5),
            Self::Rgb5a1 => red(5) << 11 | green(5) << 6 | blue(5) << 1 | 1,
            Self::Rgba4 => red(4) << 12 | green(4) << 8 | blue(4) << 4 | 0xF,
        }
    }

    pub fn decode(self, pixel: u32) -> Color {
        let part = |shift: u32, bits: u32| {
            let value = (pixel >> shift & ((1 << bits) - 1)) << (8 - bits);
            (value | value >> bits) as u8
        };
        match self {
            Self::Rgba8 => Color::rgb(part(24, 8), part(16, 8), part(8, 8)),
            Self::Rgb8 => Color::rgb(part(16, 8), part(8, 8), part(0, 8)),
            Self::Rgb565 => Color::rgb(part(11, 5), part(5, 6), part(0, 5)),
            Self::Rgb5a1 => Color::rgb(part(11, 5), part(6, 5), part(1, 5)),
            Self::Rgba4 => Color::rgb(part(12, 4), part(8, 4), part(4, 4)),
        }
    }

    pub fn pixel(self, words: &[u32], index: usize) -> u32 {
        let bits = self.bytes_per_pixel() * 8;
        let (at, shift) = (index * bits / 32, index * bits % 32);
        let next = words.get(at + 1).copied().unwrap_or(0);
        ((u64::from(next) << 32 | u64::from(words[at])) >> shift & ((1 << bits) - 1)) as u32
    }

    pub fn encode_canvas(self, canvas: &Canvas) -> Option<Vec<u32>> {
        let mut encoder = Encoder::new(self, canvas.colors());
        let mut words = Vec::new();
        words.try_reserve_exact(canvas.blocks().len() * self.bytes_per_pixel()).ok()?;
        for block in canvas.blocks() {
            words.extend_from_slice(encoder.encode(*block));
        }
        Some(words)
    }
}

struct Encoder {
    format: Format,
    size: usize,
    palette: Vec<u32>,
    last: (u32, [u32; 4]),
    mixed: [u32; 4],
}

impl Encoder {
    fn new(format: Format, colors: &[Color]) -> Self {
        let palette = colors.iter().map(|color| format.encode(*color)).collect();
        let size = format.bytes_per_pixel();
        let mut encoder = Self { format, size, palette, last: (0, [0; 4]), mixed: [0; 4] };
        encoder.last.1 = encoder.pack(0, None);
        encoder
    }

    fn encode(&mut self, block: u32) -> &[u32] {
        if block != self.last.0 {
            self.last = (block, self.pack(block, None));
        }
        &self.last.1[..self.size]
    }

    fn encode_over<'a>(&'a mut self, block: u32, backdrop: &'a [u32]) -> &'a [u32] {
        let has_background = block.wrapping_sub(0x0101_0101) & !block & 0x8080_8080 != 0;
        if block == 0 {
            &backdrop[..self.size]
        } else if has_background {
            self.mixed = self.pack(block, Some(backdrop));
            &self.mixed[..self.size]
        } else {
            self.encode(block)
        }
    }

    fn pack(&self, block: u32, backdrop: Option<&[u32]>) -> [u32; 4] {
        let bits = self.size * 8;
        let mut words = [0; 4];
        for (index, color) in block.to_le_bytes().into_iter().enumerate() {
            let (at, shift) = (index * bits / 32, index * bits % 32);
            let pixel = match backdrop {
                Some(backdrop) if color == 0 => self.format.pixel(backdrop, index),
                _ => self.palette[usize::from(color)],
            };
            let value = u64::from(pixel) << shift;
            words[at] |= value as u32;
            if let Some(next) = words.get_mut(at + 1) {
                *next |= (value >> 32) as u32;
            }
        }
        words
    }
}

static DISPLAY: Local<Option<Option<Display>>> = Local::new(None);

fn with_display<R>(access: impl FnOnce(&Display) -> R) -> Option<R> {
    DISPLAY.with(|display| {
        let display = display.get_or_insert_with(|| match Display::connect() {
            Ok(display) => Some(display),
            Err(error) => {
                crate::log!("描画サービスにつなげません: {error}");
                None
            }
        });
        display.as_ref().map(access)
    })
}

fn picture(panel: Panel) -> Option<Picture> {
    with_display(|display| display.picture(usize::from(!panel.is_top)))?
}

pub(crate) fn wait_for_emulated_update(nanoseconds: i64) -> Option<bool> {
    let is_connected = DISPLAY.with(|display| matches!(display, Some(Some(_))));
    if is_connected { with_display(|display| display.wait(nanoseconds)) } else { None }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Framebuffer {
    first: usize,
    second: Option<usize>,
    step: usize,
    pub format: Format,
}

impl Framebuffer {
    pub fn current(panel: Panel) -> Option<Self> {
        if is_emulator() {
            let Picture { left, right, stride, mode } = picture(panel)?;
            return Self::new(panel, &EMULATED, mode, stride, left, right);
        }
        let is_second_shown = panel.register(0x78) & 1 != 0;
        let left = panel.register(if is_second_shown { 0x6C } else { 0x68 });
        let right = panel.register(if is_second_shown { 0x98 } else { 0x94 });
        Self::new(panel, &PHYSICAL, panel.register(0x70), panel.register(0x90), left, right)
    }

    fn new(panel: Panel, memory: &Memory, mode: u32, stride: u32, left: u32, right: u32) -> Option<Self> {
        let is_stereo = panel.is_top && mode & 1 << 5 != 0;
        let is_wide = panel.is_top && mode & (1 << 5 | 1 << 6) == 0;
        let step = if is_wide { stride * 2 } else { stride } as usize;
        let second = match (is_stereo, is_wide) {
            (true, _) => Some(right),
            (_, true) => Some(left.wrapping_add(stride)),
            _ => None,
        };

        let format = Format::from_register(mode)?;
        let start = |address: u32| {
            let is_valid = stride as usize >= HEIGHT * format.bytes_per_pixel()
                && stride.is_multiple_of(4)
                && address.is_multiple_of(4)
                && memory.contains(address, step * (panel.width - 1) + stride as usize);
            is_valid.then(|| (memory.locate)(address))
        };
        Some(Self { first: start(left)?, second: second.and_then(start), step, format })
    }

    pub fn left_only(self) -> Self {
        Self { second: None, ..self }
    }

    pub fn region(self, area: Area) -> Region {
        debug_assert!(area.y.is_multiple_of(4) && area.height.is_multiple_of(4) && area.bottom() <= HEIGHT);
        let offset = area.x * self.step + (HEIGHT - area.bottom()) * self.format.bytes_per_pixel();
        let start = |address: usize| address + offset;
        let framebuffer = Self { first: start(self.first), second: self.second.map(start), ..self };
        Region { framebuffer, width: area.width, height: area.height }
    }
}

struct Memory {
    ranges: &'static [Range<usize>],
    locate: fn(u32) -> usize,
}

const PHYSICAL: Memory =
    Memory { ranges: &[0x1800_0000..0x1860_0000, 0x2000_0000..0x3000_0000], locate: physical };
const EMULATED: Memory = Memory {
    ranges: &[0x1F00_0000..0x1F60_0000, 0x1400_0000..0x1C00_0000, 0x3000_0000..0x4000_0000],
    locate: |address| address as usize,
};

impl Memory {
    fn contains(&self, address: u32, size: usize) -> bool {
        let start = address as usize;
        self.ranges.iter().any(|range| range.start <= start && start + size <= range.end)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Region {
    framebuffer: Framebuffer,
    width: usize,
    height: usize,
}

impl Region {
    pub fn format(self) -> Format {
        self.framebuffer.format
    }

    pub fn words_per_column(self) -> usize {
        self.height * self.framebuffer.format.bytes_per_pixel() / 4
    }

    fn words(self) -> usize {
        let copies = if self.framebuffer.second.is_some() { 2 } else { 1 };
        self.width * copies * self.words_per_column()
    }

    fn column(self, x: usize) -> impl Iterator<Item = *mut u32> {
        let Framebuffer { first, second, step, .. } = self.framebuffer;
        core::iter::once(first).chain(second).map(move |start| (start + x * step) as *mut u32)
    }

    pub fn save(self) -> Option<Vec<u32>> {
        let mut contents = Vec::new();
        contents.try_reserve_exact(self.words()).ok()?;
        for column in (0..self.width).flat_map(|x| self.column(x)) {
            contents.extend_from_slice(self.read(column));
        }
        Some(contents)
    }

    pub fn restore(self, contents: &[u32]) {
        let columns = (0..self.width).flat_map(|x| self.column(x));
        for (column, saved) in columns.zip(contents.chunks_exact(self.words_per_column())) {
            write(column, saved);
        }
    }

    pub fn draw(self, canvas: &Canvas, shown: &[u32], backdrop: Option<&[u32]>) {
        let mut encoder = Encoder::new(self.framebuffer.format, canvas.colors());
        let size = encoder.size;
        let blocks_per_column = self.height / 4;
        for (x, column) in canvas.blocks().chunks_exact(blocks_per_column).enumerate() {
            let shown = shown.get(x * blocks_per_column..).unwrap_or(&[]);
            let backdrop = backdrop.and_then(|words| words.get(x * self.words_per_column()..));
            for (row, block) in column.iter().enumerate() {
                if shown.get(row) == Some(block) {
                    continue;
                }
                let words = match backdrop {
                    Some(backdrop) => encoder.encode_over(*block, &backdrop[row * size..]),
                    None => encoder.encode(*block),
                };
                for start in self.column(x) {
                    for (at, word) in words.iter().enumerate() {
                        unsafe { start.add(row * size + at).write_volatile(*word) };
                    }
                }
            }
        }
    }

    pub fn stamp(self, picture: &[u32], backup: &mut Vec<u32>) {
        backup.clear();
        if backup.try_reserve_exact(self.words()).is_err() {
            return;
        }
        for (x, column) in picture.chunks_exact(self.words_per_column()).enumerate() {
            for start in self.column(x) {
                backup.extend_from_slice(self.read(start));
                write(start, column);
            }
        }
    }

    pub fn write(self, picture: &[u32]) {
        for (x, column) in picture.chunks_exact(self.words_per_column()).enumerate() {
            self.column(x).for_each(|start| write(start, column));
        }
    }

    pub fn holds(self, picture: &[u32]) -> bool {
        const EVERY: usize = 8;
        let columns = picture.chunks_exact(self.words_per_column()).enumerate().step_by(EVERY);
        let first = self.framebuffer.first;
        columns
            .into_iter()
            .all(|(x, column)| self.read((first + x * self.framebuffer.step) as *mut u32) == column)
    }

    fn read<'a>(self, column: *mut u32) -> &'a [u32] {
        unsafe { core::slice::from_raw_parts(column, self.words_per_column()) }
    }
}

fn write(column: *mut u32, words: &[u32]) {
    unsafe { column.copy_from_nonoverlapping(words.as_ptr(), words.len()) };
}

#[cfg(test)]
mod tests {
    use super::*;

    const FORMATS: [Format; 5] = [Format::Rgba8, Format::Rgb8, Format::Rgb565, Format::Rgb5a1, Format::Rgba4];
    const WIDTH: usize = 30;

    fn memory(format: Format) -> (Vec<u32>, Region) {
        let step = HEIGHT * format.bytes_per_pixel();
        let mut memory = vec![0_u32; step * WIDTH / 4];
        let first = memory.as_mut_ptr() as usize;
        let framebuffer = Framebuffer { first, second: None, step, format };
        (memory, Region { framebuffer, width: WIDTH, height: HEIGHT })
    }

    fn canvas_with_red(area: Area) -> Canvas {
        let mut canvas = Canvas::new(WIDTH, HEIGHT, Color::Black).unwrap();
        canvas.fill(area, Color::Red);
        canvas
    }

    #[test]
    fn pixels_land_in_the_right_place_in_every_format() {
        let canvas = canvas_with_red(Area::new(7, 9, 1, 1));
        let expected: [&[u8]; 5] =
            [&[0xFF, 0x60, 0x70, 0xFF], &[0x60, 0x70, 0xFF], &[0x8C, 0xFB], &[0x99, 0xFB], &[0x6F, 0xF7]];
        for (format, expected) in FORMATS.into_iter().zip(expected) {
            let (memory, region) = memory(format);
            region.draw(&canvas, &[], None);
            let bytes: Vec<u8> = memory.iter().flat_map(|word| word.to_le_bytes()).collect();
            let size = format.bytes_per_pixel();
            let pixels: Vec<&[u8]> = bytes.chunks_exact(size).collect();
            let at = 7 * HEIGHT + (HEIGHT - 1 - 9);
            assert_eq!(pixels[at], expected, "{format:?}");
            let others = pixels.iter().enumerate().filter(|(index, _)| *index != at);
            assert!(others.map(|(_, pixel)| *pixel).all(|pixel| pixel == pixels[0]), "{format:?}");
        }
    }

    #[test]
    fn white_and_black_use_the_whole_range() {
        let whites = FORMATS.map(|format| format.encode(Color::rgb(255, 255, 255)));
        assert_eq!(whites, [0xFFFF_FFFF, 0xFF_FFFF, 0xFFFF, 0xFFFF, 0xFFFF]);
        let blacks = FORMATS.map(|format| format.encode(Color::rgb(0, 0, 0)));
        assert_eq!(blacks, [0xFF, 0, 0, 1, 0xF], "透明度だけが残る");
        let greens = FORMATS.map(|format| format.encode(Color::rgb(0, 255, 0)));
        assert_eq!(greens, [0x00FF_00FF, 0xFF00, 0x07E0, 0x07C1, 0x0F0F]);
    }

    #[test]
    fn colors_come_back_from_every_format() {
        for (format, lost_bits) in FORMATS.into_iter().zip([0, 0, 3, 3, 4]) {
            for color in [Color::Red, Color::Purple, Color::rgb(0, 0, 0), Color::rgb(255, 255, 255)] {
                let decoded = format.decode(format.encode(color));
                let parts = |color: Color| color.bits().to_le_bytes();
                for (before, after) in parts(color).into_iter().zip(parts(decoded)) {
                    assert!(before.abs_diff(after) < 1 << lost_bits, "{format:?} {color:?} {decoded:?}");
                }
            }
            let pixels: Vec<u32> = (0..4).map(|index| format.encode(Color::rgb(index * 60, 0, 90))).collect();
            let mut picture = vec![0; format.bytes_per_pixel()];
            pixels.iter().enumerate().for_each(|(at, pixel)| {
                let shift = at * format.bytes_per_pixel() * 8;
                let value = u64::from(*pixel) << (shift % 32);
                picture[shift / 32] |= value as u32;
                if let Some(next) = picture.get_mut(shift / 32 + 1) {
                    *next |= (value >> 32) as u32;
                }
            });
            for (at, pixel) in pixels.iter().enumerate() {
                assert_eq!(format.pixel(&picture, at), *pixel, "{format:?}");
            }
        }
    }

    #[test]
    fn drawing_the_difference_gives_the_same_picture() {
        let before = canvas_with_red(Area::new(3, 10, 12, 50));
        let after = canvas_with_red(Area::new(9, 17, 20, 99));
        for format in FORMATS {
            let (whole, region) = memory(format);
            region.draw(&after, &[], None);
            let (partial, region) = memory(format);
            region.draw(&before, &[], None);
            region.draw(&after, before.blocks(), None);
            assert!(whole == partial, "{format:?}");
        }
    }

    #[test]
    fn a_backdrop_shows_through_only_where_nothing_is_drawn() {
        let canvas = canvas_with_red(Area::new(3, 9, 12, 51));
        for format in FORMATS {
            let ((backdrop, _), (memory, region)) = (memory(format), memory(format));
            let backdrop: Vec<u32> =
                (0..backdrop.len() as u32).map(|word| word.wrapping_mul(0x0103_0507)).collect();
            region.draw(&canvas, &[], Some(&backdrop));
            let size = format.bytes_per_pixel();
            let pixels = |words: &[u32]| -> Vec<Vec<u8>> {
                let bytes: Vec<u8> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
                bytes.chunks_exact(size).map(Vec::from).collect()
            };
            let red = pixels(&[format.encode(Color::Red), 0])[0].clone();
            for (at, (shown, behind)) in pixels(&memory).iter().zip(pixels(&backdrop)).enumerate() {
                let (x, y) = (at / HEIGHT, HEIGHT - 1 - at % HEIGHT);
                let is_drawn = (3..15).contains(&x) && (9..60).contains(&y);
                assert_eq!(*shown, if is_drawn { red.clone() } else { behind }, "{format:?} {x} {y}");
            }
        }
    }

    #[test]
    fn both_copies_get_the_same_picture() {
        let canvas = canvas_with_red(Area::new(3, 10, 12, 50));
        let ((left, region), (right, other)) = (memory(Format::Rgb8), memory(Format::Rgb8));
        let framebuffer = Framebuffer { second: Some(other.framebuffer.first), ..region.framebuffer };
        Region { framebuffer, ..region }.draw(&canvas, &[], None);
        assert!(left == right && left.iter().any(|word| *word != left[0]));
    }

    #[test]
    fn saved_contents_come_back() {
        for format in FORMATS {
            let (mut memory, region) = memory(format);
            memory.iter_mut().zip(1..).for_each(|(word, value)| *word = value);
            let before = memory.clone();
            let saved = region.save().unwrap();
            region.draw(&canvas_with_red(Area::new(0, 0, WIDTH, HEIGHT)), &[], None);
            assert!(memory != before);
            region.restore(&saved);
            assert!(memory == before, "{format:?}");
        }
    }

    #[test]
    fn the_mode_decides_where_to_draw() {
        const LEFT: u32 = 0x1800_0000;
        const RIGHT: u32 = 0x1810_0000;
        const STRIDE: u32 = 720;
        let framebuffer =
            |panel, mode: u32| Framebuffer::new(panel, &PHYSICAL, 1 | mode, STRIDE, LEFT, RIGHT);

        let flat = framebuffer(TOP, 1 << 6).unwrap();
        assert_eq!((flat.first, flat.second, flat.step), (physical(LEFT), None, 720));
        let stereo = framebuffer(TOP, 1 << 5).unwrap();
        assert_eq!((stereo.first, stereo.second), (physical(LEFT), Some(physical(RIGHT))));
        let wide = framebuffer(TOP, 0).unwrap();
        assert_eq!((wide.first, wide.second, wide.step), (physical(LEFT), Some(physical(LEFT) + 720), 1440));
        assert_eq!(framebuffer(BOTTOM, 0).unwrap().second, None, "下画面に横800画素はない");

        let area = Area::new(28, 16, 344, 208);
        let start = |framebuffer: Framebuffer| framebuffer.region(area).framebuffer;
        assert_eq!(start(stereo).first, physical(LEFT) + 28 * 720 + 16 * 3);
        assert_eq!(start(stereo).second, Some(physical(RIGHT) + 28 * 720 + 16 * 3));
        assert_eq!(start(wide).first, physical(LEFT) + 28 * 1440 + 16 * 3);
    }

    #[test]
    fn wrong_settings_are_rejected() {
        const ADDRESS: u32 = 0x1800_0000;
        let bottom = |mode, stride, left| Framebuffer::new(BOTTOM, &PHYSICAL, mode, stride, left, 0);
        assert!(bottom(1, 720, ADDRESS).is_some());
        assert_eq!(bottom(5, 720, ADDRESS), None, "知らない形式");
        assert_eq!(bottom(1, 716, ADDRESS), None, "幅が足りない");
        assert_eq!(bottom(1, 720, ADDRESS + 2), None, "境界がずれている");
        assert_eq!(bottom(1, 720, 0), None, "画面のメモリではない");
        let last = 0x1860_0000 - 720 * 320;
        assert!(bottom(1, 720, last).is_some());
        assert_eq!(bottom(1, 720, last + 4), None, "途中ではみ出す");
    }

    #[test]
    fn a_wrong_right_eye_is_ignored() {
        const ADDRESS: u32 = 0x1800_0000;
        let second = |mode: u32, left, right| {
            Framebuffer::new(TOP, &PHYSICAL, 1 | mode, 720, left, right).unwrap().second
        };
        assert!(second(1 << 5, ADDRESS, ADDRESS + 0x10_0000).is_some());
        assert_eq!(second(1 << 5, ADDRESS, 0), None);
        let last_wide = 0x1860_0000 - 720 * 800;
        assert!(second(0, last_wide, 0).is_some());
        assert_eq!(second(0, last_wide + 720, 0), None, "最後の列がはみ出す");
    }

    #[test]
    fn a_stamped_picture_is_recognized_and_removed() {
        for format in FORMATS {
            let ((mut left, region), (mut right, other)) = (memory(format), memory(format));
            let framebuffer = Framebuffer { second: Some(other.framebuffer.first), ..region.framebuffer };
            let region = Region { framebuffer, ..region };
            left.iter_mut().zip(1..).for_each(|(word, value)| *word = value);
            right.iter_mut().zip(7..).for_each(|(word, value)| *word = value * 3);
            let before = (left.clone(), right.clone());

            let picture = format.encode_canvas(&canvas_with_red(Area::new(3, 10, 12, 50))).unwrap();
            let mut backup = Vec::new();
            assert!(!region.holds(&picture));
            region.stamp(&picture, &mut backup);
            assert!(region.holds(&picture) && left == picture && right == picture, "{format:?}");

            region.restore(&backup);
            assert!(!region.holds(&picture) && (left, right) == before, "{format:?}");
        }
    }

    #[test]
    fn the_next_update_is_found_from_any_line() {
        const LINE: u32 = TICKS_PER_UPDATE / 414;
        let lines = |line| {
            let scan = Scan { line, total: 414, interrupt: 402 };
            scan.ticks_until_update(4 * LINE, 25 * LINE) / LINE
        };
        assert_eq!(lines(0), 406);
        assert_eq!(lines(381), 25);
        assert_eq!(lines(382), 24 + 414, "近すぎるときは次の回まで待つ");
        assert_eq!(lines(403), 417, "割り込みの直後");
        assert_eq!(lines(406), 414);
        assert_eq!(lines(413), 407);
    }

    #[test]
    fn a_different_number_of_lines_takes_the_same_time() {
        let halfway = |total| Scan { line: 0, total, interrupt: total / 2 }.ticks_until_update(0, 0);
        assert!(halfway(414).abs_diff(TICKS_PER_UPDATE / 2) < 1000);
        assert!(halfway(828).abs_diff(TICKS_PER_UPDATE / 2) < 1000);
    }
}
