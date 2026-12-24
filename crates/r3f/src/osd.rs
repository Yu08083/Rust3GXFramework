use alloc::borrow::Cow;
use alloc::rc::Rc;
use alloc::vec;
use alloc::vec::Vec;
use core::mem::{discriminant, take};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crate::frame;
use crate::gfx::{
    Area, BOTTOM, Canvas, Color, Format, Framebuffer, HEIGHT, LINE_HEIGHT, Panel, Region, TOP, text_width,
};
use crate::sync::{Local, Mutex};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    Top,
    Bottom,
}

pub struct OSD;

impl OSD {
    pub fn notify(text: impl Into<Cow<'static, str>>) {
        Self::notify_color(text, Color::White);
    }

    pub fn notify_color(text: impl Into<Cow<'static, str>>, color: Color) {
        request(Screen::Top, Place::Corner, Content::Text(text.into(), color));
    }

    pub fn text(x: u32, y: u32, text: impl Into<Cow<'static, str>>) {
        Self::draw_text(Screen::Top, x, y, text, Color::White);
    }

    pub fn draw_text(screen: Screen, x: u32, y: u32, text: impl Into<Cow<'static, str>>, color: Color) {
        request(screen, Place::At(x, y), Content::Text(text.into(), color));
    }

    pub fn draw_box(screen: Screen, x: u32, y: u32, width: u32, height: u32, color: Color) {
        if width > 0 && height > 0 {
            request(screen, Place::At(x, y), Content::Box { width, height, color });
        }
    }

    pub fn fps() -> u32 {
        FPS_WANTED_FOR.store(FramesPerSecond::PERIOD * 2, Ordering::Relaxed);
        IS_ACTIVE.store(true, Ordering::Relaxed);
        FPS.load(Ordering::Relaxed)
    }

    pub fn load() -> u32 {
        frame::load()
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Place {
    Corner,
    At(u32, u32),
}

#[derive(Clone, PartialEq, Debug)]
enum Content {
    Text(Cow<'static, str>, Color),
    Box { width: u32, height: u32, color: Color },
}

struct Request {
    screen: Screen,
    place: Place,
    content: Content,
}

static REQUESTS: Mutex<Vec<Request>> = Mutex::new(Vec::new());

static IS_ACTIVE: AtomicBool = AtomicBool::new(false);

fn request(screen: Screen, place: Place, content: Content) {
    REQUESTS.lock().push(Request { screen, place, content });
    IS_ACTIVE.store(true, Ordering::Release);
}

pub(crate) fn hold_requests() -> impl Drop {
    REQUESTS.lock()
}

const BOX_HEIGHT: usize = 16;
const PADDING: usize = 4;
const MARGIN: usize = 4;

struct Item {
    id: u32,
    place: Place,
    content: Content,
    area: Area,
    frames_left: u32,
    order: Option<usize>,
}

impl Item {
    fn draw(&self, canvas: &mut Canvas, origin: Area) {
        const TEXT_TOP: usize = (BOX_HEIGHT - LINE_HEIGHT) / 2;
        let area = Area { x: self.area.x - origin.x, y: self.area.y - origin.y, ..self.area };
        match &self.content {
            Content::Text(text, color) => {
                canvas.text(area.x + PADDING, area.y + TEXT_TOP, area.width - PADDING * 2, text, *color);
            }
            Content::Box { color, .. } => canvas.fill(area, *color),
        }
    }
}

fn lifetime(place: Place) -> u32 {
    match place {
        Place::Corner => 180,
        Place::At(..) => 3,
    }
}

struct Sheet {
    ids: Vec<u32>,
    area: Area,
    picture: Rc<Vec<u32>>,
    format: Format,
    drawn: Vec<Drawn>,
    replaced: Vec<Drawn>,
}

struct Drawn {
    region: Region,
    picture: Rc<Vec<u32>>,
    backup: Vec<u32>,
}

impl Drawn {
    fn erase(self) {
        if self.region.holds(&self.picture) {
            self.region.restore(&self.backup);
        }
    }
}

impl Sheet {
    const MAX_DRAWN: usize = 3;

    fn new(items: &[Item], ids: Vec<u32>, area: Area, format: Format) -> Option<Self> {
        let picture = Self::picture(items, &ids, area, format)?;
        Some(Self { ids, area, picture, format, drawn: Vec::new(), replaced: Vec::new() })
    }

    fn picture(items: &[Item], ids: &[u32], area: Area, format: Format) -> Option<Rc<Vec<u32>>> {
        let mut canvas = Canvas::new(area.width, area.height, Color::Black)?;
        for item in items.iter().filter(|item| ids.contains(&item.id)) {
            item.draw(&mut canvas, area);
        }
        format.encode_canvas(&canvas).map(Rc::new)
    }

    fn draw(&mut self, items: &[Item], framebuffer: Framebuffer) {
        self.replaced.drain(..).for_each(Drawn::erase);
        if framebuffer.format != self.format {
            let picture = Self::picture(items, &self.ids, self.area, framebuffer.format);
            let Some(picture) = picture else { return };
            (self.picture, self.format) = (picture, framebuffer.format);
        }
        let region = framebuffer.region(self.area);
        let picture = &self.picture;
        match self.drawn.iter_mut().find(|drawn| drawn.region == region) {
            Some(drawn) if region.holds(&drawn.picture) => {
                if !Rc::ptr_eq(&drawn.picture, picture) {
                    region.write(picture);
                    drawn.picture = picture.clone();
                }
            }
            Some(drawn) => {
                region.stamp(picture, &mut drawn.backup);
                drawn.picture = picture.clone();
            }
            None => {
                let is_full = self.drawn.len() == Self::MAX_DRAWN;
                let mut backup = if is_full { self.drawn.remove(0).backup } else { Vec::new() };
                region.stamp(picture, &mut backup);
                self.drawn.push(Drawn { region, picture: picture.clone(), backup });
            }
        }
    }

    fn erase(&mut self) {
        self.replaced.drain(..).chain(self.drawn.drain(..)).for_each(Drawn::erase);
    }
}

struct Layer {
    panel: Panel,
    items: Vec<Item>,
    sheets: Vec<Sheet>,
    shown: Option<Framebuffer>,
}

impl Layer {
    const fn new(panel: Panel) -> Self {
        Self { panel, items: Vec::new(), sheets: Vec::new(), shown: None }
    }

    fn refresh(&mut self) {
        self.shown = Framebuffer::current(self.panel);
        if let Some(framebuffer) = self.shown {
            self.sheets.iter_mut().for_each(|sheet| sheet.draw(&self.items, framebuffer));
        }
    }

    fn accept(&mut self, requests: Vec<(Place, Content)>) {
        static NEXT_ID: AtomicU32 = AtomicU32::new(0);
        for item in &mut self.items {
            item.frames_left -= 1;
            item.order = None;
        }
        let mut changed: Vec<(usize, Place, Content)> = Vec::new();
        for (order, (place, content)) in requests.into_iter().enumerate() {
            let is_same = |item: &&mut Item| item.place == place && item.content == content;
            if let Some(item) = self.items.iter_mut().find(is_same) {
                (item.order, item.frames_left) = (Some(order), lifetime(place));
            } else if !changed.iter().any(|(_, other, same)| *other == place && *same == content) {
                changed.push((order, place, content));
            }
        }
        for (order, place, content) in changed {
            let area = self.area_of(place, &content);
            let is_replaced = |item: &mut Item| match place {
                Place::Corner => item.place == place && item.area.y == area.y,
                Place::At(..) => {
                    let has_same_kind = discriminant(&item.content) == discriminant(&content);
                    item.order.is_none() && item.place == place && has_same_kind
                }
            };
            self.items.extract_if(.., is_replaced).next();
            let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
            let frames_left = lifetime(place);
            self.items.push(Item { id, place, content, area, frames_left, order: Some(order) });
        }
        self.items.retain(|item| item.frames_left > 0);
        self.items.sort_by_key(|item| item.order);
    }

    fn area_of(&self, place: Place, content: &Content) -> Area {
        let (width, height) = match content {
            Content::Text(text, _) => {
                ((text_width(text) + PADDING * 2).min(self.panel.width - MARGIN * 2), BOX_HEIGHT)
            }
            Content::Box { width, height, .. } => {
                let height = (*height as usize).min(HEIGHT).next_multiple_of(4);
                ((*width as usize).min(self.panel.width), height)
            }
        };
        let (x, y) = match place {
            Place::Corner => (self.panel.width - MARGIN - width, self.free_row()),
            Place::At(x, y) => (x as usize, y as usize),
        };
        Area::new(x.min(self.panel.width - width), y.min(HEIGHT - height) & !3, width, height)
    }

    fn free_row(&self) -> usize {
        const ROWS: usize = 5;
        const PITCH: usize = BOX_HEIGHT + 4;
        const BOTTOM: usize = HEIGHT - MARGIN - BOX_HEIGHT;

        let time_left = |y: &usize| {
            let notices = self.items.iter().filter(|item| item.place == Place::Corner && item.area.y == *y);
            notices.map(|item| item.frames_left).max().unwrap_or(0)
        };
        (0..ROWS).map(|row| BOTTOM - row * PITCH).min_by_key(time_left).unwrap_or(BOTTOM)
    }

    fn arrange(&mut self) {
        let mut old = take(&mut self.sheets);
        let format = self.shown.map_or(Format::Rgb8, |framebuffer| framebuffer.format);
        for (area, ids) in groups(&self.items) {
            let kept = old.iter().position(|sheet| sheet.ids == ids);
            let sheet = match kept {
                Some(index) => Some(old.swap_remove(index)),
                None => Sheet::new(&self.items, ids, area, format),
            };
            self.sheets.extend(sheet);
        }
        self.sheets.sort_unstable_by_key(|sheet| sheet.area.x);

        for mut old in old {
            if let Some(sheet) = self.sheets.iter_mut().find(|sheet| sheet.area == old.area) {
                sheet.drawn.append(&mut old.drawn);
                sheet.replaced.append(&mut old.replaced);
            } else if let Some(sheet) = self.sheets.iter_mut().find(|sheet| sheet.area.overlaps(old.area)) {
                sheet.replaced.append(&mut old.drawn);
                sheet.replaced.append(&mut old.replaced);
            } else {
                old.erase();
            }
        }
    }
}

fn groups(items: &[Item]) -> Vec<(Area, Vec<u32>)> {
    let mut groups: Vec<(Area, Vec<u32>)> = Vec::new();
    for item in items {
        let (mut area, mut ids) = (item.area, vec![item.id]);
        while let Some(index) = groups.iter().position(|(other, _)| other.overlaps(area)) {
            let (other, mut below) = groups.swap_remove(index);
            area = area.union(other);
            below.append(&mut ids);
            ids = below;
        }
        groups.push((area, ids));
    }
    groups
}

struct Osd {
    top: Layer,
    bottom: Layer,
    speed: FramesPerSecond,
}

static OSD_STATE: Local<Osd> =
    Local::new(Osd { top: Layer::new(TOP), bottom: Layer::new(BOTTOM), speed: FramesPerSecond::START });

impl Osd {
    fn layers(&mut self) -> [&mut Layer; 2] {
        [&mut self.top, &mut self.bottom]
    }
}

static FPS: AtomicU32 = AtomicU32::new(0);
static FPS_WANTED_FOR: AtomicU32 = AtomicU32::new(0);

struct FramesPerSecond {
    frames: u32,
    swaps: u32,
    has_swapped: bool,
    shown: Option<Framebuffer>,
}

impl FramesPerSecond {
    const START: Self = Self { frames: 0, swaps: 0, has_swapped: false, shown: None };
    const PERIOD: u32 = 60;

    fn look(&mut self, shown: Option<Framebuffer>) {
        self.has_swapped |= shown != self.shown;
        self.shown = shown;
    }

    fn count_frame(&mut self) {
        self.frames += 1;
        self.swaps += u32::from(take(&mut self.has_swapped));
        if self.frames == Self::PERIOD {
            FPS.store(self.swaps, Ordering::Relaxed);
            (self.frames, self.swaps) = (0, 0);
        }
    }

    fn stop(&mut self) {
        FPS.store(0, Ordering::Relaxed);
        *self = Self::START;
    }
}

pub(crate) fn is_active() -> bool {
    IS_ACTIVE.load(Ordering::Acquire)
}

pub(crate) fn draw() {
    OSD_STATE.with(|osd| {
        osd.layers().into_iter().filter(|layer| !layer.sheets.is_empty()).for_each(Layer::refresh);
        osd.speed.look(Framebuffer::current(TOP));
        osd.speed.count_frame();
    });
}

pub(crate) fn is_visible() -> bool {
    OSD_STATE.with(|osd| osd.layers().iter().any(|layer| !layer.sheets.is_empty()))
}

pub(crate) fn follow_late_swap() {
    OSD_STATE.with(|osd| {
        for layer in osd.layers() {
            if !layer.sheets.is_empty() && Framebuffer::current(layer.panel) != layer.shown {
                layer.refresh();
            }
        }
        osd.speed.look(Framebuffer::current(TOP));
    });
}

pub(crate) fn accept_requests() {
    IS_ACTIVE.store(false, Ordering::Release);
    let requests = take(&mut *REQUESTS.lock());
    let (mut top, mut bottom) = (Vec::new(), Vec::new());
    for Request { screen, place, content } in requests {
        let requests = if screen == Screen::Top { &mut top } else { &mut bottom };
        requests.push((place, content));
    }
    OSD_STATE.with(|osd| {
        for (layer, requests) in osd.layers().into_iter().zip([top, bottom]) {
            layer.accept(requests);
            layer.arrange();
        }

        let fps_wanted_for = FPS_WANTED_FOR.load(Ordering::Relaxed).saturating_sub(1);
        FPS_WANTED_FOR.store(fps_wanted_for, Ordering::Relaxed);
        if fps_wanted_for == 0 {
            osd.speed.stop();
        }
        if fps_wanted_for > 0 || osd.layers().iter().any(|layer| !layer.items.is_empty()) {
            IS_ACTIVE.store(true, Ordering::Release);
        }
    });
}

pub(crate) fn hide() {
    OSD_STATE.try_with(|osd| {
        for sheet in osd.layers().into_iter().flat_map(|layer| &mut layer.sheets) {
            sheet.erase();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(layer: &mut Layer, contents: &[(u32, u32, Content)]) {
        let requests = contents.iter().map(|(x, y, content)| (Place::At(*x, *y), content.clone()));
        layer.accept(requests.collect());
        layer.arrange();
    }

    fn layer_with(contents: &[(u32, u32, Content)]) -> Layer {
        let mut layer = Layer::new(TOP);
        ask(&mut layer, contents);
        layer
    }

    fn text(text: &'static str) -> Content {
        Content::Text(text.into(), Color::White)
    }

    fn block(width: u32, height: u32) -> Content {
        Content::Box { width, height, color: Color::Green }
    }

    fn areas(layer: &Layer) -> Vec<Area> {
        layer.sheets.iter().map(|sheet| sheet.area).collect()
    }

    fn contents(layer: &Layer) -> Vec<Content> {
        let ids = &layer.sheets[0].ids;
        layer.items.iter().filter(|item| ids.contains(&item.id)).map(|item| item.content.clone()).collect()
    }

    #[test]
    fn overlapping_things_share_one_sheet() {
        let layer = layer_with(&[(200, 4, text("aa")), (4, 10, text("bbbb")), (4, 20, text("cc"))]);
        assert_eq!(areas(&layer), [Area::new(4, 8, 32, 28), Area::new(200, 4, 20, 16)], "左から順");
        let layer = layer_with(&[(0, 0, block(10, 8)), (100, 40, block(10, 8)), (5, 4, block(100, 40))]);
        assert_eq!(areas(&layer), [Area::new(0, 0, 110, 48)]);
        assert_eq!(layer.sheets[0].ids.len(), 3);
    }

    #[test]
    fn a_gauge_is_replaced_but_its_background_stays() {
        let gauge = |length| [(0, 0, block(50, 16)), (0, 0, block(length, 16)), (0, 0, text("HP"))];
        let mut layer = layer_with(&gauge(20));
        assert_eq!(contents(&layer), [block(50, 16), block(20, 16), text("HP")]);
        let picture = layer.sheets[0].picture.clone();
        ask(&mut layer, &gauge(20));
        assert!(Rc::ptr_eq(&layer.sheets[0].picture, &picture), "同じものを頼み続ける間は、作り直さない");
        ask(&mut layer, &gauge(21));
        assert_eq!(contents(&layer), [block(50, 16), block(21, 16), text("HP")]);
        let [background, front, name] = gauge(22);
        ask(&mut layer, &[front, background, name]);
        assert_eq!(contents(&layer), [block(22, 16), block(50, 16), text("HP")], "後のものほど上");
    }

    #[test]
    fn everything_stays_on_the_screen() {
        let layer = layer_with(&[(1000, 1000, block(1000, 7))]);
        assert_eq!(areas(&layer), [Area::new(0, 232, 400, 8)]);
        let layer = layer_with(&[(399, 239, text("a")), (0, 3, block(1, 1))]);
        assert_eq!(areas(&layer), [Area::new(0, 0, 1, 4), Area::new(386, 224, 14, 16)]);
        let long: &'static str =
            "ああああああああああああああああああああああああああああああああああああああああ";
        assert_eq!(areas(&layer_with(&[(0, 0, text(long))])), [Area::new(0, 0, 392, 16)]);
    }

    #[test]
    fn a_new_notice_takes_the_place_of_the_oldest() {
        let mut layer = Layer::new(TOP);
        let notice = |number: u32| (Place::Corner, Content::Text(number.to_string().into(), Color::White));
        for number in 0..7 {
            layer.accept(vec![notice(number), notice(number)]);
        }
        layer.arrange();
        let mut rows: Vec<(usize, &Content)> =
            layer.items.iter().map(|item| (item.area.y, &item.content)).collect();
        rows.sort_by_key(|(y, _)| *y);
        let texts = [4, 3, 2, 6, 5].map(|number| notice(number).1);
        let expected: Vec<(usize, &Content)> = [140, 160, 180, 200, 220].into_iter().zip(&texts).collect();
        assert_eq!(rows, expected);
        assert_eq!(layer.sheets.len(), 5);
    }

    #[test]
    fn things_disappear_when_nobody_asks() {
        let mut layer = layer_with(&[(0, 0, text("a"))]);
        for frame in 1..=3 {
            ask(&mut layer, &[]);
            assert_eq!(layer.sheets.len(), usize::from(frame < 3));
        }
    }
}
