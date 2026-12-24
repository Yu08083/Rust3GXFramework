use alloc::format;
use alloc::string::ToString;

use crate::clock::DateTime;
use crate::controller::Controller;
use crate::file::File;
use crate::gfx::{BOTTOM, Color, TOP, save_screen};
use crate::osd::{self, OSD};
use crate::pause;
use crate::settings::settings;

pub fn run() {
    if let Some(keys) = settings(|settings| settings.screenshot_key)
        && Controller::is_only_key_pressed(keys)
    {
        take();
    }
}

fn take() {
    let time = DateTime::now().to_string().replace(':', "-");
    let path = |number: u32, side: &str| match number {
        1 => format!("Screenshots/{time} {side}.bmp"),
        _ => format!("Screenshots/{time} ({number}) {side}.bmp"),
    };
    let is_new = |number: &u32| !File::exists(&path(*number, "top"));
    let number = (1..).find(is_new).expect("the numbers do not run out");

    let paused = pause::pause();
    pause::settle();
    osd::hide();
    let is_saved = save_screen(&path(number, "top"), TOP) && save_screen(&path(number, "bottom"), BOTTOM);
    drop(paused);
    if is_saved {
        OSD::notify("スクリーンショットを保存しました");
    } else {
        OSD::notify_color("スクリーンショットを保存できませんでした", Color::Red);
    }
}
