use core::sync::atomic::{AtomicU32, Ordering};

use crate::controller::Controller;
use crate::gfx::{self, Scan, TICKS_PER_UPDATE};
use crate::plugin::PluginHeader;
use crate::sync::{Local, is_plugin_thread};
use crate::sys::loader::{Event, Events};
use crate::sys::{GameStatus, Handle, is_emulator, svc};
use crate::{code, osd, pause, tools};

const TICKS_PER_SECOND: u64 = 268_111_856;

const TICKS_PER_MILLISECOND: u32 = 268_112;

static FRAME: Local<Option<Frame>> = Local::new(None);
static READY: AtomicU32 = AtomicU32::new(0);
static LOAD: AtomicU32 = AtomicU32::new(0);

struct Frame {
    status: GameStatus,
    events: Option<Events>,
    woke_at: u64,
    frames: u32,
    busy_ticks: u64,
}

pub(crate) fn init(ready: Handle) {
    READY.store(ready.0, Ordering::Relaxed);
    let frame = Frame {
        status: GameStatus::locate(),
        events: Events::connect(PluginHeader::get()),
        woke_at: svc::system_tick(),
        frames: 0,
        busy_ticks: 0,
    };
    FRAME.with(|current| *current = Some(frame));
}

pub(crate) fn start_game() {
    let ready = READY.swap(0, Ordering::Relaxed);
    if ready != 0 {
        let _ = svc::signal_event(Handle(ready));
    }
}

pub(crate) fn wait() {
    #[cfg(target_arch = "arm")]
    crate::rt::check_stack();
    FRAME.with(|frame| {
        let Some(frame) = frame else { return };
        if osd::is_active() && frame.shows_game() {
            if osd::is_visible() {
                frame.follow_late_swap();
            }
            osd::accept_requests();
        }
        frame.rest_until_update();
        if osd::is_active() && frame.shows_game() {
            osd::draw();
        }
        frame.count();
        if let Some(events) = &frame.events {
            respond(events);
        }
    });
    Controller::update();
}

pub(crate) fn is_game_in_front() -> bool {
    FRAME.with(|frame| frame.as_ref().is_some_and(|frame| frame.status.is_foreground()))
}

pub(crate) fn load() -> u32 {
    LOAD.load(Ordering::Relaxed)
}

pub fn sleep(milliseconds: u32) {
    if !is_plugin_thread() {
        svc::sleep_thread(i64::from(milliseconds) * 1_000_000);
        return;
    }
    let end = svc::system_tick() + u64::from(milliseconds) * TICKS_PER_SECOND / 1000;
    while svc::system_tick() < end {
        wait();
    }
}

impl Frame {
    fn shows_game(&self) -> bool {
        self.status.is_foreground() && !pause::is_paused()
    }

    fn rest(&mut self, ticks: u32) {
        self.busy_ticks += svc::system_tick() - self.woke_at;
        svc::sleep_thread(ticks_to_ns(u64::from(ticks)));
        self.woke_at = svc::system_tick();
    }

    fn rest_until_update(&mut self) {
        const DELAY: u32 = 43_000;
        if is_emulator() && self.rest_on_emulator() {
            return;
        }
        let next = Scan::current().map(|scan| scan.ticks_until_update(DELAY, TICKS_PER_MILLISECOND));
        self.rest(next.unwrap_or(TICKS_PER_UPDATE));
    }

    fn rest_on_emulator(&mut self) -> bool {
        const SLICE_NS: i64 = 1_000_000;
        const LIMIT: u32 = 20;
        for _ in 0..LIMIT {
            self.busy_ticks += svc::system_tick() - self.woke_at;
            let is_updated = gfx::wait_for_emulated_update(SLICE_NS);
            self.woke_at = svc::system_tick();
            match is_updated {
                Some(true) => break,
                Some(false) if self.shows_game() => osd::follow_late_swap(),
                Some(false) => {}
                None => return false,
            }
        }
        true
    }

    fn follow_late_swap(&mut self) {
        self.rest(TICKS_PER_MILLISECOND);
        if self.shows_game() {
            osd::follow_late_swap();
        }
    }

    fn count(&mut self) {
        const FRAMES_PER_SECOND: u32 = 60;
        const TICKS_PER_MICROSECOND: u32 = 268;
        self.frames += 1;
        if self.frames == FRAMES_PER_SECOND {
            let busy = u32::try_from(self.busy_ticks).unwrap_or(u32::MAX);
            LOAD.store(busy / FRAMES_PER_SECOND / TICKS_PER_MICROSECOND, Ordering::Relaxed);
            (self.frames, self.busy_ticks) = (0, 0);
        }
    }
}

pub(crate) fn respond(events: &Events) {
    let Some(notice) = events.poll() else { return };
    match notice.event {
        Event::Sleep => events.clear(notice),
        Event::AboutToSwap => {
            code::suspend();
            tools::suspend_watching();
            events.acknowledge();
            events.wait_until_restored();
            tools::resume_watching();
            code::resume();
        }
        Event::AboutToExit => {
            tools::suspend_watching();
            pause::force_resume();
            events.acknowledge();
            svc::exit_thread();
        }
    }
}

fn ticks_to_ns(ticks: u64) -> i64 {
    ((ticks * 15_277) >> 12) as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tick_conversion_is_close() {
        let error = ticks_to_ns(TICKS_PER_SECOND) - 1_000_000_000;
        assert!(error.abs() < 50_000, "1秒あたりの誤差 {error}ns");
    }
}
