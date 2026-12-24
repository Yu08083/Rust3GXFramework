#![cfg_attr(not(test), no_std)]
#![cfg_attr(not(target_arch = "arm"), allow(dead_code))]
#![allow(clippy::missing_safety_doc)]

extern crate alloc;

mod arm;
mod clock;
mod code;
mod controller;
mod exception;
mod file;
mod frame;
mod gfx;
mod global;
mod heap;
mod hook;
#[doc(hidden)]
pub mod log;
mod menu;
mod osd;
mod pause;
#[doc(hidden)]
pub mod plugin;
mod probe;
mod process;
mod random;
#[cfg(target_arch = "arm")]
mod rt;
mod running;
mod settings;
mod sync;
mod sys;
mod tools;
mod ui;

pub use arm::Registers;
pub use clock::{Clock, DateTime};
pub use controller::{Controller, Key, Touch};
pub use file::{Directory, DirectoryEntry, File};
pub use frame::sleep;
pub use gfx::Color;
pub use global::Global;
pub use hook::Hook;
pub use menu::{MenuEntry, MenuFolder, PluginMenu};
pub use osd::{OSD, Screen};
pub use probe::Probe;
pub use process::Process;
pub use random::Random;
pub use ui::{Keyboard, MessageBox, Theme};

pub use alloc::boxed::Box;
pub use alloc::string::{String, ToString};
pub use alloc::vec::Vec;
pub use alloc::{format, vec};
