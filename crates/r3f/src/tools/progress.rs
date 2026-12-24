use crate::controller::Key;
use crate::gfx::Area;
use crate::sys::svc;
use crate::ui::{Stage, draw_frame, theme};

pub struct Progress<'a> {
    stage: &'a mut Stage,
    title: &'static str,
    drawn_at: u64,
    pub is_cancelled: bool,
}

impl<'a> Progress<'a> {
    pub fn new(stage: &'a mut Stage, title: &'static str) -> Self {
        Self { stage, title, drawn_at: svc::system_tick(), is_cancelled: false }
    }

    pub fn update(&mut self, done: u32, total: u32) -> bool {
        const INTERVAL: u64 = 26_811_186;
        if svc::system_tick() - self.drawn_at < INTERVAL {
            return true;
        }
        self.stage.draw(|top, bottom| {
            let theme = theme();
            let area = draw_frame(top, self.title, &[]);
            let bar = Area::new(area.x, area.y + 40, area.width, 16);
            top.outline(bar, theme.frame);
            let full = bar.width - 4;
            let width = (full as u64 * u64::from(done) / u64::from(total.max(1))) as usize;
            top.fill(Area::new(bar.x + 2, bar.y + 2, width.min(full), bar.height - 4), theme.text);
            draw_frame(bottom, "", &[(Key::B, "やめる")]);
        });
        self.is_cancelled |= self.stage.poll().is_some_and(|input| input.is(Key::B));
        self.drawn_at = svc::system_tick();
        !self.is_cancelled
    }
}
