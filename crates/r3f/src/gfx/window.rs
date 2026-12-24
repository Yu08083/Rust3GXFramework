use alloc::rc::Rc;
use alloc::vec::Vec;

use super::bitmap::{self, Scale};
use super::canvas::{Area, Canvas};
use super::color::Color;
use super::lcd::{BOTTOM, Format, Framebuffer, Panel, Region, TOP};
use crate::heap;
use crate::sync::Local;

const TOP_AREA: Area = Area::new(30, 20, 340, 200);
pub(crate) const BOTTOM_AREA: Area = Area::new(20, 20, 280, 200);

const PLACES: [(Panel, Area); 2] = [(TOP, TOP_AREA), (BOTTOM, BOTTOM_AREA)];

struct Window {
    index: usize,
    canvas: Canvas,
    region: Region,
    backup: Option<Vec<u32>>,
    shown: Vec<u32>,
    backdrop: Option<Rc<Vec<u32>>>,
    fill: u32,
}

impl Window {
    fn open(index: usize, background: Color) -> Option<Self> {
        let (panel, area) = PLACES[index];
        let framebuffer = Framebuffer::current(panel)?;
        let canvas = Canvas::new(area.width, area.height, background)?;
        let mut shown = Vec::new();
        shown.try_reserve_exact(canvas.blocks().len()).ok()?;
        let region = framebuffer.region(area);
        let backup = region.save();
        Some(Self { index, canvas, region, backup, shown, backdrop: None, fill: panel.set_fill(0) })
    }

    fn present(&mut self) {
        let backdrop = self.backdrop.as_ref().map(|picture| picture.as_slice());
        self.region.draw(&self.canvas, &self.shown, backdrop);
        self.shown.clear();
        self.shown.extend_from_slice(self.canvas.blocks());
    }

    fn follow_swap(&mut self) {
        let (panel, area) = PLACES[self.index];
        let Some(framebuffer) = Framebuffer::current(panel) else { return };
        let region = framebuffer.region(area);
        if region != self.region {
            self.restore_contents();
            let format = region.format();
            let backdrop = self.backdrop.take().filter(|_| format == self.region.format());
            self.region = region;
            self.backup = region.save();
            self.set_backdrop(backdrop.or_else(|| load_backdrop(self.index, format)));
            self.present();
        }
    }

    fn set_backdrop(&mut self, backdrop: Option<Rc<Vec<u32>>>) {
        self.canvas.has_shadow = backdrop.is_some();
        self.backdrop = backdrop;
        self.shown.clear();
    }

    fn restore_contents(&mut self) {
        if let Some(backup) = self.backup.take() {
            self.region.restore(&backup);
        }
    }
}

const BACKDROP_FILES: [&str; 2] = ["TopBackground.bmp", "BottomBackground.bmp"];

type Backdrop = Option<(Format, Option<Rc<Vec<u32>>>)>;

static BACKDROPS: Local<[Backdrop; 2]> = Local::new([None, None]);

fn load_backdrop(index: usize, format: Format) -> Option<Rc<Vec<u32>>> {
    BACKDROPS.with(|backdrops| {
        let backdrop = &mut backdrops[index];
        if !matches!(backdrop, Some((known, _)) if *known == format) {
            *backdrop = None;
            let (_, area) = PLACES[index];
            let size = (area.width, area.height);
            let picture = bitmap::load(BACKDROP_FILES[index], size, format, Scale::Cover);
            *backdrop = Some((format, picture.filter(|_| heap::has_room(32 * 1024)).map(Rc::new)));
        }
        backdrop.as_ref().and_then(|(_, picture)| picture.clone())
    })
}

pub(crate) fn drop_backdrops() -> bool {
    let shown = BORROWED.try_with(|borrowed| {
        let windows = borrowed.iter_mut().flatten().filter(|window| window.backdrop.is_some());
        windows.map(|window| window.set_backdrop(None)).count()
    });
    let Some(shown) = shown else { return false };
    let kept = BACKDROPS.try_with(|backdrops| {
        let pictures = backdrops.iter_mut().filter(|backdrop| matches!(backdrop, Some((_, Some(_)))));
        pictures.map(|backdrop| *backdrop = None).count()
    });
    shown + kept.unwrap_or(0) > 0
}

static BORROWED: Local<Option<[Window; 2]>> = Local::new(None);

pub(crate) fn borrow(background: Color) -> bool {
    let windows = Window::open(0, background).and_then(|top| {
        let bottom = Window::open(1, background);
        if bottom.is_none() {
            TOP.set_fill(top.fill);
        }
        Some([top, bottom?])
    });
    BORROWED.with(|borrowed| {
        *borrowed = windows;
        for window in borrowed.iter_mut().flatten() {
            window.set_backdrop(load_backdrop(window.index, window.region.format()));
        }
        borrowed.is_some()
    })
}

pub(crate) fn is_borrowed() -> bool {
    BORROWED.with(|borrowed| borrowed.is_some())
}

pub(crate) fn draw(draw: impl FnOnce(&mut Canvas, &mut Canvas)) {
    BORROWED.with(|borrowed| {
        if let Some([top, bottom]) = borrowed {
            draw(&mut top.canvas, &mut bottom.canvas);
            top.present();
            bottom.present();
        }
    });
}

pub(crate) fn show_picture(path: Option<&str>) -> bool {
    BORROWED.with(|borrowed| {
        let Some([_, window]) = borrowed else { return false };
        let format = window.region.format();
        window.set_backdrop(load_backdrop(window.index, format));
        let Some(path) = path else { return true };
        let size = (window.canvas.width, window.canvas.height);
        let picture = bitmap::load(path, size, format, Scale::Contain).map(Rc::new);
        let is_loaded = picture.is_some();
        if is_loaded {
            window.set_backdrop(picture);
        }
        is_loaded
    })
}

pub(crate) fn follow_swap() {
    BORROWED.with(|borrowed| borrowed.iter_mut().flatten().for_each(Window::follow_swap));
}

pub(crate) fn release() {
    for mut window in BORROWED.try_with(Option::take).flatten().into_iter().flatten() {
        window.restore_contents();
        PLACES[window.index].0.set_fill(window.fill);
    }
}
