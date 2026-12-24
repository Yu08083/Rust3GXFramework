use alloc::string::String;
use core::ffi::CStr;
use core::fmt::{self, Write};
use core::sync::atomic::{AtomicI32, Ordering};

use super::ipc::{Session, header, readable_buffer, shared_buffer};
use super::{Handle, Result, svc};
use crate::log::Line;
use crate::plugin::PluginHeader;

pub struct Loader(Session);

const PORT: &CStr = c"plg:ldr";

impl Loader {
    pub fn connect() -> Result<Self> {
        const ATTEMPTS: u32 = 20;
        for _ in 1..ATTEMPTS {
            if let Ok(session) = Session::connect(PORT) {
                return Ok(Self(session));
            }
            svc::sleep_thread(5_000_000);
        }
        Session::connect(PORT).map(Self)
    }

    fn arbiter(&self) -> Result<Handle> {
        let [_descriptor, handle] = self.0.call::<{ header(9, 0, 0) }, 0, 2>([])?;
        Ok(Handle(handle))
    }

    pub fn plugin_path(&self) -> Result<String> {
        let mut path = [0; 255];
        self.0.call::<{ header(10, 0, 2) }, 2, 0>(shared_buffer(&mut path))?;
        let length = path.iter().position(|byte| *byte == 0).unwrap_or(path.len());
        Ok(String::from_utf8_lossy(&path[..length]).into_owned())
    }

    fn show_error(&self, title: &CStr, body: &CStr) -> Result<()> {
        let [title_size, title] = readable_buffer(title.to_bytes_with_nul());
        let [body_size, body] = readable_buffer(body.to_bytes_with_nul());
        self.0.call::<{ header(7, 1, 4) }, 5, 0>([0, title_size, title, body_size, body])?;
        Ok(())
    }
}

pub fn show_error(title: &CStr, text: fmt::Arguments<'_>) {
    const LIMIT: usize = 400;
    let mut line = Line::<LIMIT>::new();
    let _ = line.write_fmt(text);
    let mut body = [0_u8; LIMIT + 1];
    for (output, character) in body.iter_mut().zip(line.as_str().chars()) {
        *output = if character.is_ascii() { character as u8 } else { b'?' };
    }
    if let (Ok(body), Ok(loader)) = (CStr::from_bytes_until_nul(&body), Loader::connect()) {
        let _ = loader.show_error(title, body);
    }
}

#[derive(Clone, Copy)]
pub struct Notice {
    pub event: Event,
    raw: i32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Event {
    Sleep,
    AboutToSwap,
    AboutToExit,
}

const OK: i32 = 0;
const WAITING_FOR_REPLY: i32 = -1;

pub struct Events {
    arbiter: Handle,
    event: &'static AtomicI32,
    reply: &'static AtomicI32,
}

impl Events {
    pub fn connect(plugin: &PluginHeader) -> Option<Self> {
        let arbiter = Loader::connect().and_then(|loader| loader.arbiter()).ok()?;
        unsafe { Some(Self { arbiter, event: plugin.event.as_ref()?, reply: plugin.reply.as_ref()? }) }
    }

    pub fn poll(&self) -> Option<Notice> {
        let raw = self.event.load(Ordering::Acquire);
        let event = match raw {
            1 | 2 => Event::Sleep,
            3 => Event::AboutToSwap,
            4 => Event::AboutToExit,
            _ => return None,
        };
        Some(Notice { event, raw })
    }

    pub fn clear(&self, notice: Notice) {
        let _ = self.event.compare_exchange(notice.raw, OK, Ordering::AcqRel, Ordering::Relaxed);
    }

    pub fn acknowledge(&self) {
        for _ in 0..100 {
            if self.reply.load(Ordering::Acquire) == WAITING_FOR_REPLY {
                break;
            }
            svc::sleep_thread(1_000_000);
        }
        self.reply.store(OK, Ordering::Release);
        svc::arbiter_wake(self.arbiter, self.reply.as_ptr(), 1);
    }

    pub fn wait_until_restored(&self) {
        while self.event.load(Ordering::Acquire) != OK {
            svc::sleep_thread(5_000_000);
        }
    }
}
