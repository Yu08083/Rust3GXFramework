mod actions;
mod codes;
mod dump;
mod guide;
mod names;
mod options;
mod path;
mod patterns;
mod pointers;
mod progress;
mod references;
mod regions;
mod screenshot;
mod search;
mod trace;
mod viewer;
mod watchlist;

use alloc::borrow::Cow;
use alloc::format;

use self::search::Search;
pub(crate) use self::trace::{
    abandon as abandon_stops, hold_records, on_exception, resume as resume_watching,
    suspend as suspend_watching,
};
use crate::controller::Key;
use crate::file;
use crate::menu::{MenuEntry, MenuFolder};
use crate::osd::OSD;
use crate::ui::ask;

pub(crate) fn folder(about: Cow<'static, str>) -> MenuFolder {
    let mut folder = MenuFolder::new("ツール");
    if guide::exists() {
        folder +=
            MenuEntry::action("ガイド", |_| guide::open()).note("このゲームについての説明や画像を見ます。");
    }
    folder += MenuEntry::action("チートコード", |_| codes::open()).note(
        "アクションリプレイ形式のコードを使います。ファイルから読み込むことも、ここで作ることもできます。",
    );
    let mut search = Search::new();
    folder += MenuEntry::action("メモリ検索", move |_| search.open())
        .note("所持金や体力などの値が、メモリのどこにあるかを探します。");
    folder += MenuEntry::action("メモリビューア", |_| viewer::open_last())
        .note("ゲームのメモリを、16進数・構造体・命令の3通りで見て、書き換えます。");
    folder += MenuEntry::action("文字とバイト列の検索", |_| patterns::open())
        .note("ゲームに出ている文や、決まった並びのデータが、メモリのどこにあるかを探します。");
    folder += MenuEntry::action("ポインター検索の結果", |_| pointers::open())
        .note("起動し直しても使えるように、値までの道すじを探したものです。メモリビューアから探し始めます。");
    folder += MenuEntry::action("見張り", |_| watchlist::open())
        .note("選んだ値を、ゲームの画面に出し続けたり、変わっていく様子を表に記録したりします。");
    folder += MenuEntry::action("デバッガー", |_| trace::open()).note(
        "命令が動くたびに、レジスターと呼び出し元を記録します。そこで止めて、1命令ずつ進めることもできます。",
    );
    folder += MenuEntry::action("名前の一覧", |_| names::open())
        .note("アドレスに付けた名前を見ます。IDA や Ghidra から書き出した一覧も読み込めます。");
    folder += MenuEntry::action("メモリの書き出し", |_| dump::open())
        .note("ゲームのメモリの内容を、SDカードのファイルにします。");
    folder += MenuEntry::new("速さを画面に出す", |_| {
        OSD::text(260, 4, format!("{} FPS  {}マイクロ秒", OSD::fps(), OSD::load()));
    })
    .note("ゲームの描画回数（FPS）と、プラグインが1フレームに使った時間を、右上に出します。");
    folder += MenuEntry::action("設定", |_| options::open());
    folder += MenuEntry::action("このプラグインについて", move |_| {
        let version = concat!("Rust3GXFramework ", env!("CARGO_PKG_VERSION"));
        let text = format!("{about}\n\n{version}\n\nファイルを置く場所\n{}/", file::home());
        ask("このプラグインについて", text.trim_start(), &[(Key::B, "戻る")]);
    });
    folder
}

pub(crate) fn prepare() {
    codes::prepare();
    trace::update_catching();
}

pub(crate) fn run() {
    codes::run();
    screenshot::run();
    watchlist::run();
    trace::run();
}
