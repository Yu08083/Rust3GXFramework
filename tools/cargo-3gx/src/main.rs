mod build;
mod bytes;
mod convert;
mod elf;
mod format;
mod template;

use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "\
使い方:
  cargo 3gx build [名前...]     plugins/ のプラグインをビルドして dist/ に出力（名前を省くと全部）
  cargo 3gx new <名前>          plugins/ に新しいプラグインの雛形を作る
  cargo 3gx inspect <ファイル>  .3gx の内容を表示する";

fn main() -> ExitCode {
    let mut arguments: Vec<String> = std::env::args().skip(1).collect();
    if arguments.first().is_some_and(|first| first == "3gx") {
        arguments.remove(0);
    }

    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let result = match arguments.as_slice() {
        ["build", names @ ..] => build::run(names),
        ["new", name] => template::create(name),
        ["inspect", file] => inspect(Path::new(file)),
        _ => Err(USAGE.into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn inspect(path: &Path) -> Result<(), String> {
    let file = std::fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let plugin = format::Plugin::parse(&file)?;
    let (info, image) = (&plugin.info, &plugin.image);

    let targets = match info.targets.as_slice() {
        [] => "全タイトル".into(),
        targets => targets.iter().map(|&low| format::title_id(low)).collect::<Vec<_>>().join(", "),
    };
    let [major, minor, patch, _] = info.version.to_be_bytes();
    let swap = if info.swaps_to_sd() { "あり（旧3DSのみ）" } else { "なし" };

    println!("名前        {}", info.title);
    println!("作者        {}", info.author);
    println!("概要        {}", info.summary);
    println!("版          {major}.{minor}.{patch}");
    println!("対象        {targets}");
    println!("コード      {}", kib(image.code.len()));
    println!("定数        {}", kib(image.rodata.len()));
    println!("変数        {}", kib(image.data.len() + image.bss_size as usize));
    println!("ヒープ      {}", kib(plugin.heap_size().unwrap_or(0) as usize));
    println!("SDへの退避  {swap}");
    Ok(())
}

fn kib(bytes: usize) -> String {
    format!("{:.1} KiB", bytes as f64 / 1024.0)
}
