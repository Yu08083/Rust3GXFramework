use crate::build::{find_root, write};

pub fn create(name: &str) -> Result<(), String> {
    let is_valid = name.starts_with(|first: char| first.is_ascii_lowercase())
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
    if !is_valid {
        return Err("名前は英小文字で始め、英小文字・数字・ハイフン・下線だけを使ってください".into());
    }
    let directory = find_root()?.join("plugins").join(name);
    if directory.exists() {
        return Err(format!("plugins/{name} はすでにあります"));
    }

    write(&directory.join("Cargo.toml"), MANIFEST.replace("{name}", name).as_bytes())?;
    write(&directory.join("src/main.rs"), MAIN.replace("{name}", name).as_bytes())?;
    println!("plugins/{name} を作りました。`cargo 3gx build {name}` でビルドできます");
    println!(
        "src/main.rs の targets に、対象のゲームのタイトルIDを書いてください。行ごと消すと、全てのゲームで動きます"
    );
    Ok(())
}

const MANIFEST: &str = r#"[package]
name = "{name}"
version = "0.1.0"
edition.workspace = true

[[bin]]
name = "{name}"
path = "src/main.rs"
test = false
bench = false

[dependencies]
r3f = { workspace = true }
"#;

const MAIN: &str = r#"#![no_std]
#![no_main]

use r3f::*;

plugin! {
    title: "{name}",
    author: "作者名",
    targets: [0x0004000000000000],
}

fn main() {
    let mut menu = PluginMenu::new("{name}");
    menu += MenuEntry::new("HPを固定", keep_hp).note("ON の間、毎フレーム書き込みます");
    menu += MenuEntry::action("所持金を変更", set_money);
    menu.run();
}

fn keep_hp(_: &mut MenuEntry) {
    Process::write16(0x0800_0000, 999);
}

fn set_money(_: &mut MenuEntry) {
    if let Some(money) = Keyboard::new("所持金").max(9_999_999).open() {
        Process::write32(0x0800_0004, money);
    }
}
"#;
