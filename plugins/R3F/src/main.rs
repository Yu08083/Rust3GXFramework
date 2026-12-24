#![no_std]
#![no_main]

use r3f::*;

plugin! {
    title: "Rust3GXFramework",
    author: "ゆう",
    summary: "どのゲームでも使える解析プラグイン",
}

fn main() {
    let mut menu = PluginMenu::new("Rust3GXFramework");
    menu.set_about("どのゲームでも使える、解析用のプラグインです。");
    menu.add_tools();
    menu.run();
}
