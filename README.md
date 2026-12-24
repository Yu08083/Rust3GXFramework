# Rust3GXFramework（R3F）

Rust だけで 3DS のゲームプラグイン（`.3gx`）を書くための、解析に強いフレームワークです。
書き方とメニューは CTRPluginFramework（CTRPF）に近く、ゲームを調べる道具は最初から全部入っています。

- **devkitPro 不要** — 安定版の Rust だけでビルドできます
- **条件なしで使える** — 0BSD。表示義務も、ソース公開や配布の条件もありません
- **ゲームの中で解析できる** — 逆アセンブラ、実行の記録、1命令ずつの実行、メモリの監視、ポインター検索
- **後始末が要らない** — 書き換えた命令とフックは、チートを OFF にすると自動で元に戻ります
- **軽い** — 待機中は1フレームに数百命令。使っていない機能は動きません

![R3F.3gx のメニュー、メモリビューア、デバッガー](docs/screens.png)

> **状態: 0.3.0。** PC 上の自動テストとエミュレーター（Azahar）では動いていますが、**実機での動作はまだ確認していません**。
> 最初は `R3F.3gx` で、メニューの開閉・HOME への移動・ゲームの終了ができることを確かめてください。

## すぐに使う — R3F.3gx

[Releases](../../releases) の `R3F.3gx` は、このフレームワークのツールをそのまま並べた解析プラグインです。どのゲームでも使えます。

1. `R3F.3gx` を SD カードに入れます
   - 1つのゲームで使うなら、`/luma/plugins/<タイトルID>/` に置きます
   - 全てのゲームで使うなら、名前を `default.3gx` に変えて `/luma/plugins/` に置きます
2. Luma3DS の Rosalina メニューで Plugin Loader を有効にして、ゲームを起動します
3. ゲーム中に **SELECT** を押します

プラグインローダーが入った公式の Luma3DS（v13.0 以降）を想定しています。

## 自分でビルドする（Windows）

1. [rustup](https://rustup.rs) を入れます
2. `build.bat` を実行します（初回は、必要な版の Rust を rustup が自動で入れます）
3. `plugins` フォルダーの全てのプラグインが、`dist` にできます。最初に入っているのは `R3F.3gx` です

## 自分のプラグインを作る

```
cargo 3gx new my-plugin
cargo 3gx build my-plugin
cargo 3gx inspect dist/my-plugin.3gx
```

`new` で `plugins/my-plugin` に雛形ができ、`build` で `dist/my-plugin.3gx` になります。`inspect` は `.3gx` の中身を見ます。

```rust
#![no_std]
#![no_main]

use r3f::*;

plugin! {
    title: "サンプル",
    author: "ゆう",
    targets: [0x0004000000086200],
}

fn main() {
    let mut menu = PluginMenu::new("サンプル");
    menu += MenuEntry::new("HPを固定", keep_hp).note("HPが減らなくなります");
    menu += MenuEntry::new("壁抜け", no_clip);
    menu += MenuEntry::new("ダメージ変更", change_damage).settings(choose_damage);
    menu += MenuEntry::new("弾が減らない", infinite_ammo);

    let mut items = MenuFolder::new("アイテム");
    items += MenuEntry::action("所持金を変更", set_money);
    menu += items;
    menu.run();
}

fn keep_hp(_: &mut MenuEntry) {
    if let Some(hp) = Process::follow(0x0080_0000, &[0x10, 0x24]) {
        Process::write16(hp, 999);
    }
}

fn no_clip(_: &mut MenuEntry) {
    Process::patch(0x0012_3450, 0xE320_F000);
}

static DAMAGE: Hook<extern "C" fn(u32, i32) -> i32> = Hook::new(on_damage);
static PERCENT: Global<i32> = Global::new(50);

extern "C" fn on_damage(player: u32, amount: i32) -> i32 {
    DAMAGE.original()(player, amount * PERCENT.get() / 100)
}

fn change_damage(entry: &mut MenuEntry) {
    if entry.was_just_activated()
        && let Some(address) = Process::find("E92D4070 E1A04000 E59F?0??")
    {
        DAMAGE.enable(address);
    }
}

fn choose_damage(_: &mut MenuEntry) {
    if let Some(choice) = Keyboard::new("受けるダメージ").choose(&["半分", "なし"]) {
        PERCENT.set([50, 0][choice]);
    }
}

static ON_SHOOT: Probe = Probe::new(|registers| registers.r[1] = 99);

fn infinite_ammo(_: &mut MenuEntry) {
    ON_SHOOT.enable(0x0024_5690);
}

fn set_money(_: &mut MenuEntry) {
    if let Some(money) = Keyboard::new("所持金").max(999_999).open() {
        Process::write32(0x0830_1234, money);
    }
}
```

- `MenuEntry::new` の関数は、ON の間、毎フレーム呼ばれます。`action` は A を押すたびに1回、`settings` は X を押すと1回です
- `Process::patch`・`Hook`・`Probe` は、OFF にすると自動で元に戻ります。失敗した理由は、メニューでそのチートを選ぶと赤く出ます
- `Hook` は関数の差し替え、`Probe` は関数の途中への割り込みで、全てのレジスターを読み書きできます
- `Process::find` はコード全体を探すので、ON にした直後だけ呼びます
- フックの中では、メニューやダイアログを使えません。値の受け渡しには `Global` を使います

全ての機能は [API](docs/API.md) にあります。

## ツール

どのプラグインでも、メニューで **START** を押すと開きます。`R3F.3gx` のように、`menu.add_tools()` で最初の画面に直接並べることもできます。

| ツール | できること |
|---|---|
| チートコード | アクションリプレイ形式のコードの読み込み・作成・編集（[対応表](docs/ACTION_REPLAY.md)） |
| メモリ検索 | 値や増減での絞り込み。1回分は元に戻せる |
| メモリビューア | 16進・構造体・命令の3通りの表示と書き換え。分岐先やポインターへ移動し、B で戻る |
| 文字とバイト列の検索 | UTF-16・UTF-8 の文字と、`?` を含むバイト列 |
| ポインター検索 | 起動し直しても変わらない場所からの道すじを探し、次の起動で絞り込む |
| 見張り | 値をゲームの画面に出し続け、変化を CSV に記録する |
| デバッガー | 命令が動くたびにレジスター・呼び出し元・スタックを記録。条件を付けて止め、1命令ずつ進める |
| 名前の一覧 | IDA・Ghidra・`nm` などの一覧（`Symbols.txt`）を読み、全ての画面に名前を出す |
| メモリの書き出し | 範囲を選んでファイルにする |
| 速さを画面に出す | ゲームの FPS と、プラグインが1フレームに使った時間 |

メモリビューアで X を押すと、選んだ場所に対する操作が出ます。

- **命令** — 使っている場所を探す、関数の先頭へ、実行を記録する、動いたら止める、nop にする、`Process::find` 用の並びを作る
- **値** — 読み書きした命令を調べる、ポインターを探す、見張りに加える、今の値に固定するコードを作る

停止中は、R で1つ進み、L で関数の中へ入り、START でレジスターを変え、B で続けます。設定の「ゲームのエラーで止める」を ON にすると、ゲームが落ちる直前で止めて、同じ画面で調べられます。

「読み書きした命令を調べる」と「ゲームのエラーで止める」は、CPU の監視機能を使うので実機専用です。

## プラグインのフォルダーに置けるファイル

`/luma/plugins/<タイトルID>/` に置きます。

| ファイル | 内容 |
|---|---|
| `TopBackground.bmp` / `BottomBackground.bmp` | メニューの背景（340×200 と 280×200 の24ビット BMP）。CTRPF 用の画像がそのまま使えます |
| `cheats.txt` | アクションリプレイのコード |
| `Symbols.txt` | `00123450 Player_Update` のように、アドレスと名前を1行に1つ。メモリの都合で、数千個までです |
| `Guide/` | メニューから読める説明（テキストと BMP） |

ツールは `Trace.txt`・`Signatures.txt`・`Pointers.txt`・`Watch.txt`・`Records/`・`Dumps/`・`Screenshots/` に結果を書きます。

## CTRPF との対応

| CTRPF（C++） | R3F（Rust） |
|---|---|
| `PatchProcess` | `main` の `menu.run()` より前 |
| `new PluginMenu("名前", …)` / `menu->Run()` | `PluginMenu::new("名前")` / `menu.run()` |
| `new MenuEntry("A", func, "説明")` | `MenuEntry::new("A", func).note("説明")` |
| `new MenuEntry("A", nullptr, func)` | `MenuEntry::action("A", func)` |
| `new MenuEntry("A", func, menuFunc)` | `MenuEntry::new("A", func).settings(menu_func)` |
| `new MenuFolder("A")` / `*folder += …` | `MenuFolder::new("A")` / `folder += …` |
| `WasJustActivated()` / `IsActivated()` / `Disable()` | `was_just_activated()` / `is_activated()` / `disable()` |
| ホットキー | `MenuEntry::hotkey("説明", keys)` と `entry.key(0)` |
| `Process::Read32(addr, x)`（`x` に入る） | `Process::read32(addr)`（`Option<u32>` が返る） |
| `Process::Patch(addr, x, &original)` | `Process::patch(addr, x)`（元の値は自動で覚える） |
| `Controller::IsKeysDown(Key::L \| Key::A)` | `Controller::is_key_down(Key::L \| Key::A)` |
| `Keyboard("A").Open(x)` / 選択肢の `Open()` | `Keyboard::new("A").open()` / `choose(&[…])` |
| `MessageBox("文")()` / 「はい・いいえ」 | `MessageBox::show("文")` / `MessageBox::yes_no("文")` |
| `hook.Initialize(addr, func)` / `Enable()` | `Hook::new(func)` / `enable(addr)` |
| 途中に割り込むフック | `Probe::new(func)` / `enable(addr)` |
| `OSD::Notify` / 画面への文字と図形 | `OSD::notify` / `OSD::text`・`draw_text`・`draw_box` |
| `File` / `Directory` | `File` / `Directory` |
| `Sleep(Milliseconds(100))` | `sleep(100)` |
| `static int x = 0;` | `static X: Global<i32> = Global::new(0);` |
| `.plgInfo` | `plugin! { … }` |

CTRPF のコードは使っていません。名前と役割を合わせて、中身は全て新しく書いたものです（[ライセンスと出典](docs/SOURCES.md)）。

## 今の制限

- 効果音の再生、ボタンを押したことにする機能、プラグイン独自のスレッドはまだありません
- Thumb 命令の関数には、フックも割り込みもできません
- `memory: Mib5` / `Mib10` は、旧3DSで HOME を開いたときに、フックの途中にいたスレッドが落ちる可能性があります。既定の `Mib2` では起きません

## ドキュメント

[API](docs/API.md)・[設計](docs/DESIGN.md)・[テスト](docs/TESTING.md)・[アクションリプレイ](docs/ACTION_REPLAY.md)・[3GX の形式](docs/3GX_FORMAT.md)・[ライセンスと出典](docs/SOURCES.md)

## ライセンス

[0BSD](LICENSE)。著作権表示なしで、改変・再配布・商用利用ができます。同梱のフォントは Public Domain です。
