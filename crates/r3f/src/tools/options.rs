use alloc::format;
use alloc::string::String;

use crate::controller::Key;
use crate::gfx::Area;
use crate::menu::hotkey;
use crate::settings::{Settings, settings};
use crate::tools::trace;
use crate::ui::{List, Stage, draw_frame, theme};

#[derive(Clone, Copy)]
enum Item {
    OpenKey,
    ScreenshotKey,
    RemembersCheats,
    CatchesCrashes,
}

const ITEMS: [Item; 4] = [Item::OpenKey, Item::ScreenshotKey, Item::RemembersCheats, Item::CatchesCrashes];

impl Item {
    fn name(self) -> &'static str {
        match self {
            Self::OpenKey => "メニューを開くボタン",
            Self::ScreenshotKey => "スクリーンショットのボタン",
            Self::RemembersCheats => "ON のチートを次回も使う",
            Self::CatchesCrashes => "ゲームのエラーで止める",
        }
    }

    fn note(self) -> &'static str {
        match self {
            Self::OpenKey => "Y を押すと、最初のボタンに戻ります。",
            Self::ScreenshotKey => {
                "ゲーム中に押すと、上下の画面を画像にして保存します。Y を押すと、割り当てをなくします。"
            }
            Self::RemembersCheats => {
                "次にゲームを起動したとき、今 ON のチートを最初から ON にします。\n\
                 うまく起動しなくなったときは、メニューを開くボタンを押したまま起動すると、ON になりません。"
            }
            Self::CatchesCrashes => {
                "ゲームが無効なメモリに触るなどして落ちるときに、その場所で止めて、デバッガーを開きます。\n\
                 エミュレーターでは使えません。"
            }
        }
    }

    fn value(self, settings: &Settings) -> String {
        match self {
            Self::OpenKey => format!("{}", settings.open_key),
            Self::ScreenshotKey => settings.screenshot_key.map_or("なし".into(), |keys| format!("{keys}")),
            Self::RemembersCheats => yes_or_no(settings.remembers_cheats),
            Self::CatchesCrashes => yes_or_no(settings.catches_crashes),
        }
    }

    fn change(self, stage: &mut Stage) {
        match self {
            Self::OpenKey => {
                if let Some(keys) = hotkey::capture(stage, self.name()) {
                    settings(|settings| settings.open_key = keys);
                }
            }
            Self::ScreenshotKey => {
                if let Some(keys) = hotkey::capture(stage, self.name()) {
                    settings(|settings| settings.screenshot_key = Some(keys));
                }
            }
            Self::RemembersCheats => {
                settings(|settings| settings.remembers_cheats = !settings.remembers_cheats);
            }
            Self::CatchesCrashes => {
                settings(|settings| settings.catches_crashes = !settings.catches_crashes);
                trace::update_catching();
            }
        }
    }

    fn reset(self) {
        settings(|settings| match self {
            Self::OpenKey => settings.open_key = settings.default_open_key,
            Self::ScreenshotKey => settings.screenshot_key = None,
            Self::RemembersCheats => settings.remembers_cheats = false,
            Self::CatchesCrashes => settings.catches_crashes = false,
        });
        trace::update_catching();
    }
}

fn yes_or_no(is_on: bool) -> String {
    if is_on { "はい" } else { "いいえ" }.into()
}

pub(super) fn open() {
    let Some(mut stage) = Stage::open() else { return };
    let mut list = List::default();
    loop {
        let item = ITEMS[list.selected];
        let input = stage.show(|top, bottom| {
            let theme = theme();
            let area = draw_frame(top, "設定", &[]);
            list.draw(top, area, ITEMS.len(), |top, index, row| {
                let name = Area { width: 180, ..row };
                top.text(name.x, name.y, name.width - 6, ITEMS[index].name(), theme.text);
                let value = settings(|settings| ITEMS[index].value(settings));
                top.text(name.right(), row.y, row.width - name.width, &value, theme.text);
            });
            let buttons = [(Key::A, "変える"), (Key::Y, "最初に戻す"), (Key::B, "戻る")];
            let area = draw_frame(bottom, item.name(), &buttons);
            bottom.paragraph(area, item.note(), theme.text);
        });
        if stage.is_leaving(input) {
            return;
        }
        if input.is(Key::A) {
            item.change(&mut stage);
        } else if input.is(Key::Y) {
            item.reset();
        } else {
            list.handle(input.key, ITEMS.len());
        }
    }
}
