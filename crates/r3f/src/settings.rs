use alloc::string::String;
use alloc::vec::Vec;

use crate::controller::Key;
use crate::sync::Local;

pub(crate) struct Settings {
    pub open_key: Key,
    pub default_open_key: Key,
    pub screenshot_key: Option<Key>,
    pub remembers_cheats: bool,
    pub catches_crashes: bool,
    pub enabled_codes: Vec<String>,
}

static SETTINGS: Local<Settings> = Local::new(Settings {
    open_key: Key::Select,
    default_open_key: Key::Select,
    screenshot_key: None,
    remembers_cheats: false,
    catches_crashes: false,
    enabled_codes: Vec::new(),
});

pub(crate) fn settings<R>(access: impl FnOnce(&mut Settings) -> R) -> R {
    SETTINGS.with(access)
}
