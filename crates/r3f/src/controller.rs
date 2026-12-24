use core::fmt;
use core::ops::{Add, BitOr};
use core::sync::atomic::{AtomicU32, Ordering};

use crate::sync::Local;
use crate::sys::input::{Extra, Inputs};
use crate::sys::{is_emulator, is_new_3ds, physical};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Key(u32);

#[allow(non_upper_case_globals)]
impl Key {
    pub const A: Self = Self(1 << 0);
    pub const B: Self = Self(1 << 1);
    pub const Select: Self = Self(1 << 2);
    pub const Start: Self = Self(1 << 3);
    pub const DPadRight: Self = Self(1 << 4);
    pub const DPadLeft: Self = Self(1 << 5);
    pub const DPadUp: Self = Self(1 << 6);
    pub const DPadDown: Self = Self(1 << 7);
    pub const R: Self = Self(1 << 8);
    pub const L: Self = Self(1 << 9);
    pub const X: Self = Self(1 << 10);
    pub const Y: Self = Self(1 << 11);
    pub const ZL: Self = Self(1 << 14);
    pub const ZR: Self = Self(1 << 15);
    pub const Touchpad: Self = Self(1 << 20);
    pub const CStickRight: Self = Self(1 << 24);
    pub const CStickLeft: Self = Self(1 << 25);
    pub const CStickUp: Self = Self(1 << 26);
    pub const CStickDown: Self = Self(1 << 27);
    pub const CPadRight: Self = Self(1 << 28);
    pub const CPadLeft: Self = Self(1 << 29);
    pub const CPadUp: Self = Self(1 << 30);
    pub const CPadDown: Self = Self(1 << 31);

    pub(crate) const NONE: Self = Self(0);
    pub(crate) const DPAD: Self = Self(0xF << 4);
    const REGISTER: Self = Self(0xFFF);
    const NEW: Self = Self(0x0F00_C000);
    pub(crate) const BUTTONS: Self = Self(0xCFFF);

    const NAMES: [(Self, &str); 23] = [
        (Self::L, "L"),
        (Self::R, "R"),
        (Self::ZL, "ZL"),
        (Self::ZR, "ZR"),
        (Self::Select, "SELECT"),
        (Self::Start, "START"),
        (Self::A, "A"),
        (Self::B, "B"),
        (Self::X, "X"),
        (Self::Y, "Y"),
        (Self::DPadUp, "↑"),
        (Self::DPadDown, "↓"),
        (Self::DPadLeft, "←"),
        (Self::DPadRight, "→"),
        (Self::CPadUp, "パッド↑"),
        (Self::CPadDown, "パッド↓"),
        (Self::CPadLeft, "パッド←"),
        (Self::CPadRight, "パッド→"),
        (Self::CStickUp, "C↑"),
        (Self::CStickDown, "C↓"),
        (Self::CStickLeft, "C←"),
        (Self::CStickRight, "C→"),
        (Self::Touchpad, "タッチ"),
    ];

    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    pub(crate) const fn only(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }

    pub(crate) const fn as_buttons(self) -> Self {
        Self(self.0 & Self::BUTTONS.0 | self.0 >> 24 & Self::DPAD.0)
    }

    pub(crate) const fn without_circle_pad(self) -> Self {
        Self(self.0 & 0x0FFF_FFFF)
    }

    pub(crate) fn from_bits(bits: u32) -> Self {
        let known = Self::NAMES.iter().fold(0, |known, (key, _)| known | key.0);
        Self(bits & known)
    }

    pub(crate) fn parse(text: &str) -> Option<Self> {
        text.split('+').try_fold(Self::NONE, |keys, name| {
            Self::NAMES.iter().find(|(_, known)| *known == name).map(|(key, _)| keys | *key)
        })
    }
}

impl BitOr for Key {
    type Output = Self;
    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl Add for Key {
    type Output = Self;
    #[allow(clippy::suspicious_arithmetic_impl)]
    fn add(self, other: Self) -> Self {
        self | other
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut separator = "";
        for (_, name) in Self::NAMES.iter().filter(|(key, _)| self.contains(*key)) {
            write!(f, "{separator}{name}")?;
            separator = "+";
        }
        if *self == Self::NONE { f.write_str("なし") } else { Ok(()) }
    }
}

pub struct Controller;

impl Controller {
    pub fn is_key_down(keys: Key) -> bool {
        want(keys);
        BUTTONS.held().contains(keys)
    }

    pub fn is_key_pressed(keys: Key) -> bool {
        want(keys);
        BUTTONS.held().contains(keys) && !BUTTONS.previous().contains(keys)
    }

    pub fn is_key_released(keys: Key) -> bool {
        want(keys);
        !BUTTONS.held().contains(keys) && BUTTONS.previous().contains(keys)
    }

    pub fn circle_pad() -> (i32, i32) {
        want(Key::CPadRight);
        unpack(CIRCLE_PAD.load(Ordering::Relaxed))
    }

    pub fn c_stick() -> (i32, i32) {
        want(Key::CStickRight);
        unpack(C_STICK.load(Ordering::Relaxed))
    }

    pub(crate) fn is_only_key_pressed(keys: Key) -> bool {
        want(keys);
        let watched = keys | Key::BUTTONS;
        BUTTONS.held().only(watched) == keys && Self::keys_pressed().only(watched) != Key::NONE
    }

    pub(crate) fn keys_down() -> Key {
        BUTTONS.held()
    }

    pub(crate) fn keys_pressed() -> Key {
        Key(BUTTONS.held().0 & !BUTTONS.previous().0)
    }

    pub(crate) fn use_touch_and_circle_pad() {
        want(Key::CPadRight | Key::Touchpad);
    }

    pub(crate) fn use_everything() {
        want(Key::CPadRight | Key::Touchpad | Key::ZL);
    }

    pub(crate) fn update() {
        const HID_PAD: usize = physical(0x1014_6000);
        let mut held = if is_emulator() {
            want(Key::CPadRight);
            Key::NONE
        } else {
            let released = unsafe { (HID_PAD as *const u16).read_volatile() };
            Key(!u32::from(released)).only(Key::REGISTER)
        };

        let wanted = Key(WANTED.load(Ordering::Relaxed));
        if wanted != Key::NONE {
            let extra = SOURCE.with(|source| source.read(wanted));
            held = held | Key(extra.keys);
            CIRCLE_PAD.store(pack(extra.circle_pad), Ordering::Relaxed);
            C_STICK.store(pack(extra.c_stick), Ordering::Relaxed);
            let touch = extra.touch.map_or(NOT_TOUCHED, |(x, y)| pack((x as i16, y as i16)));
            TOUCH.store(touch, Ordering::Relaxed);
        }
        BUTTONS.advance(held);
    }
}

pub struct Touch;

impl Touch {
    pub fn is_down() -> bool {
        Self::position().is_some()
    }

    pub fn position() -> Option<(u32, u32)> {
        want(Key::Touchpad);
        let packed = TOUCH.load(Ordering::Relaxed);
        (packed != NOT_TOUCHED).then_some((packed & 0xFFFF, packed >> 16))
    }
}

static WANTED: AtomicU32 = AtomicU32::new(0);

fn want(keys: Key) {
    let extra = keys.0 & !Key::REGISTER.0;
    if extra != 0 {
        WANTED.fetch_or(extra, Ordering::Relaxed);
    }
}

struct Source {
    is_tried: bool,
    are_new_keys_tried: bool,
    inputs: Option<Inputs>,
}

static SOURCE: Local<Source> =
    Local::new(Source { is_tried: false, are_new_keys_tried: false, inputs: None });

impl Source {
    fn read(&mut self, wanted: Key) -> Extra {
        if !self.is_tried {
            self.is_tried = true;
            match Inputs::connect() {
                Ok(inputs) => self.inputs = Some(inputs),
                Err(error) => crate::log!("タッチとスライドパッドを使えません: {error}"),
            }
        }
        let Some(inputs) = &mut self.inputs else { return Extra::default() };
        if !self.are_new_keys_tried && wanted.only(Key::NEW) != Key::NONE {
            self.are_new_keys_tried = true;
            if is_new_3ds()
                && let Err(error) = inputs.connect_new_keys()
            {
                crate::log!("ZL/ZR とCスティックを使えません: {error}");
            }
        }
        inputs.read()
    }
}

static CIRCLE_PAD: AtomicU32 = AtomicU32::new(0);
static C_STICK: AtomicU32 = AtomicU32::new(0);
static TOUCH: AtomicU32 = AtomicU32::new(NOT_TOUCHED);
const NOT_TOUCHED: u32 = u32::MAX;

fn pack((x, y): (i16, i16)) -> u32 {
    u32::from(x as u16) | u32::from(y as u16) << 16
}

fn unpack(packed: u32) -> (i32, i32) {
    (i32::from(packed as i16), i32::from((packed >> 16) as i16))
}

static BUTTONS: Buttons = Buttons::new();

struct Buttons {
    held: AtomicU32,
    previous: AtomicU32,
}

impl Buttons {
    const fn new() -> Self {
        Self { held: AtomicU32::new(0), previous: AtomicU32::new(0) }
    }

    fn held(&self) -> Key {
        Key(self.held.load(Ordering::Relaxed))
    }

    fn previous(&self) -> Key {
        Key(self.previous.load(Ordering::Relaxed))
    }

    fn advance(&self, held: Key) {
        self.previous.store(self.held().0, Ordering::Relaxed);
        self.held.store(held.0, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presses_and_releases_last_one_frame() {
        let combination = Key::L | Key::A;
        BUTTONS.advance(Key::L);
        assert!(Controller::is_key_pressed(Key::L) && !Controller::is_key_pressed(combination));

        BUTTONS.advance(combination);
        assert!(Controller::is_key_pressed(combination), "そろった瞬間");
        assert!(!Controller::is_key_pressed(Key::L), "L は前から押している");
        assert!(Controller::is_only_key_pressed(combination));
        assert_eq!(Controller::keys_pressed(), Key::A);

        BUTTONS.advance(combination);
        assert!(Controller::is_key_down(combination) && !Controller::is_key_pressed(combination));

        BUTTONS.advance(Key::A);
        assert!(Controller::is_key_released(combination) && Controller::is_key_released(Key::L));
        assert!(!Controller::is_key_released(Key::A));
        assert!(!Controller::is_only_key_pressed(Key::A), "A は前から押している");

        BUTTONS.advance(Key::CPadLeft | Key::Touchpad);
        BUTTONS.advance(Key::CPadLeft | Key::Touchpad | Key::Select);
        assert!(Controller::is_only_key_pressed(Key::Select), "動きながらでも、メニューを開ける");
        BUTTONS.advance(Key::Select | Key::CPadUp);
        assert!(!Controller::is_only_key_pressed(Key::Select), "パッドを倒しただけ");
    }

    #[test]
    fn keys_are_combined_and_named() {
        assert_eq!(Key::L + Key::DPadUp, Key::L | Key::DPadUp);
        assert_eq!((Key::DPadUp | Key::L).to_string(), "L+↑");
        assert_eq!(Key::NONE.to_string(), "なし");
        for (key, name) in Key::NAMES {
            assert_eq!(Key::parse(name), Some(key));
        }
        assert_eq!(Key::parse("L+↑"), Some(Key::DPadUp | Key::L));
        assert_eq!((Key::parse("L+?"), Key::parse("")), (None, None));
    }

    #[test]
    fn the_circle_pad_works_as_the_d_pad() {
        let pairs = [
            (Key::CPadUp, Key::DPadUp),
            (Key::CPadDown, Key::DPadDown),
            (Key::CPadLeft, Key::DPadLeft),
            (Key::CPadRight, Key::DPadRight),
        ];
        for (pad, button) in pairs {
            assert_eq!((pad | Key::A | Key::Touchpad | Key::CStickUp).as_buttons(), button | Key::A);
        }
    }

    #[test]
    fn positions_keep_their_signs() {
        assert_eq!(unpack(pack((-155, 12))), (-155, 12));
        assert_eq!(unpack(pack((12, -1))), (12, -1));
    }
}
