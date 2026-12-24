use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::convert::plugin_from_elf;
use crate::format::{Plugin, title_id};

const TARGET: &str = "arm-unknown-linux-gnueabihf";
const LINKER_SCRIPT: &str = include_str!("../link.ld");

pub fn run(names: &[&str]) -> Result<(), String> {
    let root = find_root()?;
    let plugins = if names.is_empty() { all_plugins(&root)? } else { named_plugins(&root, names)? };
    if plugins.is_empty() {
        return Err("plugins/ にプラグインがありません。`cargo 3gx new <名前>` で作れます".into());
    }

    let script = root.join("target/3gx/link.ld");
    write(&script, LINKER_SCRIPT.as_bytes())?;
    for directory in &plugins {
        build_plugin(&root, directory, &script)?;
    }
    Ok(())
}

pub fn find_root() -> Result<PathBuf, String> {
    let current = std::env::current_dir().map_err(|error| error.to_string())?;
    let root = current.ancestors().find(|directory| directory.join("plugins").is_dir());
    root.map(Path::to_path_buf).ok_or_else(|| "plugins フォルダーが見つかりません".into())
}

fn all_plugins(root: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = std::fs::read_dir(root.join("plugins")).map_err(|error| error.to_string())?;
    let mut plugins: Vec<PathBuf> = entries
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.join("Cargo.toml").is_file())
        .collect();
    plugins.sort();
    Ok(plugins)
}

fn named_plugins(root: &Path, names: &[&str]) -> Result<Vec<PathBuf>, String> {
    let find = |name: &&str| {
        let candidates = [root.join("plugins").join(name), PathBuf::from(name)];
        let found = candidates.into_iter().find(|path| path.join("Cargo.toml").is_file());
        found.ok_or_else(|| format!("plugins/{name} がありません"))
    };
    names.iter().map(find).collect()
}

fn build_plugin(root: &Path, directory: &Path, script: &Path) -> Result<(), String> {
    let elf = compile(directory, script)?;
    let bytes = std::fs::read(&elf).map_err(|error| format!("{}: {error}", elf.display()))?;
    let plugin = plugin_from_elf(&bytes)?;

    let name = directory.file_name().unwrap_or_default().to_string_lossy();
    let output = root.join("dist").join(format!("{name}.3gx"));
    let file = plugin.to_bytes();
    write(&output, &file)?;

    println!("{}  ({} KiB)", output.display(), file.len().div_ceil(1024));
    println!("  SDカードの配置先: {}", install_path(&plugin, &name));
    Ok(())
}

fn install_path(plugin: &Plugin, name: &str) -> String {
    match plugin.info.targets.as_slice() {
        [] => {
            format!("/luma/plugins/default.3gx（1つのゲームだけなら /luma/plugins/<タイトルID>/{name}.3gx）")
        }
        targets => {
            let paths = targets.iter().map(|&low| format!("/luma/plugins/{}/{name}.3gx", title_id(low)));
            paths.collect::<Vec<_>>().join(", ")
        }
    }
}

fn compile(directory: &Path, script: &Path) -> Result<PathBuf, String> {
    let rustflags = [
        "-Clinker-flavor=ld.lld",
        "-Crelocation-model=static",
        "-Crelro-level=off",
        "-Ctarget-cpu=mpcore",
        "-Clink-arg=--no-eh-frame-hdr",
        &format!("-Clink-arg=-T{}", script.display()),
    ];
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = Command::new(cargo)
        .args(["build", "--release", "--target", TARGET])
        .args(["--message-format", "json-render-diagnostics", "--manifest-path"])
        .arg(directory.join("Cargo.toml"))
        .env("CARGO_ENCODED_RUSTFLAGS", rustflags.join("\x1f"))
        .env("CARGO_TARGET_ARM_UNKNOWN_LINUX_GNUEABIHF_LINKER", "rust-lld")
        .stderr(Stdio::inherit())
        .output()
        .map_err(|error| format!("cargo を起動できません: {error}"))?;
    if !output.status.success() {
        return Err("ビルドに失敗しました".into());
    }

    let messages = String::from_utf8_lossy(&output.stdout);
    let executable = messages.lines().filter_map(executable_path).next_back();
    executable.map(PathBuf::from).ok_or_else(|| "実行ファイルが作られませんでした".into())
}

fn executable_path(message: &str) -> Option<String> {
    let (_, rest) = message.split_once("\"executable\":\"")?;
    let mut path = String::new();
    let mut characters = rest.chars();
    loop {
        match characters.next()? {
            '"' => return Some(path),
            '\\' => path.push(unescape(&mut characters)?),
            character => path.push(character),
        }
    }
}

fn unescape(characters: &mut std::str::Chars) -> Option<char> {
    match characters.next()? {
        'u' => {
            let digits: String = characters.take(4).collect();
            char::from_u32(u32::from_str_radix(&digits, 16).ok()?)
        }
        character @ ('"' | '\\' | '/') => Some(character),
        _ => None,
    }
}

pub fn write(path: &Path, contents: &[u8]) -> Result<(), String> {
    let parent = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent)
        .and_then(|()| std::fs::write(path, contents))
        .map_err(|error| format!("{} に書き込めません: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_windows_paths_from_cargo_messages() {
        let message =
            r#"{"reason":"compiler-artifact","executable":"C:\\Users\\ゆう\\target\\sample","fresh":true}"#;
        assert_eq!(executable_path(message).unwrap(), r"C:\Users\ゆう\target\sample");
        assert_eq!(executable_path(r#"{"executable":null}"#), None);
        assert_eq!(executable_path(r#"{"executable":"途中"#), None);
    }
}
