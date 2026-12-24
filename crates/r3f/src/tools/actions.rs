use alloc::format;
use alloc::vec::Vec;

use super::path::Path;
use super::search::{self, Kind};
use super::trace::{self, Mark};
use super::viewer::View;
use super::{names, pointers, references, regions, watchlist};
use crate::code as rewrites;
use crate::process::{Process, code_range, is_mapped};
use crate::ui::{Keyboard, MessageBox};

#[derive(Clone, Copy, PartialEq)]
enum Action {
    GoTo,
    Follow,
    FindUses,
    FunctionStart,
    CreatePattern,
    RunHere,
    Watch,
    FindPointers,
    KeepWatching,
    GoToRegion,
    Trace,
    Stop,
    Forget,
    Nop,
    Restore,
    Freeze,
    Name,
}

impl Action {
    fn name(self) -> &'static str {
        match self {
            Self::GoTo => "アドレスを打ち込んで移動",
            Self::Follow => "ここに書かれたアドレスへ移動",
            Self::FindUses => "このアドレスを使う場所を探す",
            Self::FunctionStart => "関数の先頭へ移動",
            Self::CreatePattern => "Process::find 用の並びを作る",
            Self::RunHere => "ここまで進める",
            Self::Watch => "読み書きした命令を調べる",
            Self::FindPointers => "ここへのポインターを探す",
            Self::KeepWatching => "見張りに加える",
            Self::GoToRegion => "メモリの一覧から移動",
            Self::Trace => "実行を記録する",
            Self::Stop => "動いたら止める",
            Self::Forget => "記録や停止をやめる",
            Self::Nop => "何もしない命令（nop）にする",
            Self::Restore => "元の命令に戻す",
            Self::Freeze => "今の値に固定するコードを作る",
            Self::Name => "名前を付ける",
        }
    }
}

pub fn choose(address: u32, kind: Kind) -> Option<(u32, Option<View>)> {
    const NOP: u32 = 0xE320_F000;
    let word = address & !3;
    let is_code = code_range().contains(&address);
    let pointer = Process::read32(word).filter(|pointer| is_mapped(*pointer, 1));

    let mut actions = Vec::new();
    actions.extend(trace::stopped_at().filter(|_| is_code).map(|_| Action::RunHere));
    actions.push(Action::GoTo);
    actions.extend(pointer.filter(|_| !is_code).map(|_| Action::Follow));
    actions.push(Action::FindUses);
    if is_code {
        let mark = trace::mark(word);
        actions.push(Action::FunctionStart);
        actions.extend((mark != Some(Mark::Traced)).then_some(Action::Trace));
        actions.extend((mark != Some(Mark::Stops)).then_some(Action::Stop));
        actions.extend(mark.map(|_| Action::Forget));
        actions.push(if rewrites::is_patched(word) { Action::Restore } else { Action::Nop });
        actions.push(Action::CreatePattern);
    } else {
        actions.extend([Action::Watch, Action::FindPointers, Action::KeepWatching, Action::Freeze]);
    }
    actions.extend([Action::Name, Action::GoToRegion]);

    let labels: Vec<&str> = actions.iter().map(|action| action.name()).collect();
    match actions[Keyboard::new(format!("{address:08X}")).choose(&labels)?] {
        Action::GoTo => return Keyboard::new("アドレス").open_hex().map(|address| (address, None)),
        Action::Follow => return pointer.map(|pointer| (pointer, Some(View::Words))),
        Action::FunctionStart => {
            let start = references::function_start(address);
            if start.is_none() {
                MessageBox::show("関数の先頭が見つかりませんでした。");
            }
            return start.map(|start| (start, Some(View::Code)));
        }
        Action::GoToRegion => return regions::choose("移動先").map(|address| (address, None)),
        Action::FindUses => references::open(address),
        Action::CreatePattern => references::create_pattern(word),
        Action::RunHere => trace::advance(word),
        Action::Watch => trace::watch(address, kind.size() as u32),
        Action::FindPointers => pointers::search(address),
        Action::KeepWatching => watchlist::add(kind, Path::direct(address)),
        Action::Trace => trace::add(word, false),
        Action::Stop => trace::add(word, true),
        Action::Forget => trace::remove(word),
        Action::Nop => {
            if let Err(error) = rewrites::patch(word, &[NOP]) {
                MessageBox::show(format!("{error}"));
            }
        }
        Action::Restore => {
            rewrites::restore(|rewrite| rewrite.address == word);
        }
        Action::Freeze => search::freeze(kind, &Path::direct(address)),
        Action::Name => names::edit(address),
    }
    None
}
