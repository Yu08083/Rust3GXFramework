# API

`use r3f::*;` で、全て使えるようになります。`String`・`Vec`・`Box`・`format!`・`vec!` も入っています。

- **起動とメニュー** — [plugin](#plugin)、[PluginMenu](#pluginmenu)、[MenuFolder](#menufolder)、[MenuEntry](#menuentry)、[Controller](#controller)、[Key](#key)、[Touch](#touch)
- **ゲームのメモリと命令** — [Process](#process)、[Hook](#hook)、[Probe](#probe)、[Registers](#registers)、[Global](#global)
- **画面と入力** — [OSD](#osd)、[Screen](#screen)、[Color](#color)、[MessageBox](#messagebox)、[Keyboard](#keyboard)、[Theme](#theme)
- **ファイルと時刻など** — [File](#file)、[Directory](#directory)、[DirectoryEntry](#directoryentry)、[DateTime](#datetime)、[Clock](#clock)、[Random](#random)、[sleep](#sleep)、[log](#log)

## 起動とメニュー

### `plugin!`

プラグインを宣言する。クレートごとに1回だけ書き、同じファイルに `fn main()` を置く。

省略できるのは `summary` から後ろ。`targets` を省略すると全タイトルが対象になる。
`main` の始まりから `menu.run()` までは、ゲームの最初の命令より前に実行される。

```rust
plugin! {
    title: "サンプル",
    author: "ゆう",
    summary: "短い説明",
    description: "長い説明",
    targets: [0x0004000000086200],
    memory: Mib2,
}

fn main() {
    let menu = PluginMenu::new("サンプル");
    menu.run();
}
```

### `PluginMenu`

メニュー全体。`main` で作って項目を並べ、最後に `run` を呼ぶ。

```rust
fn main() {
    let mut menu = PluginMenu::new("サンプル");
    menu += MenuEntry::new("HPを固定", keep_hp);

    let mut items = MenuFolder::new("アイテム");
    items += MenuEntry::action("所持金を変更", set_money);
    menu += items;

    menu.run();
}
```

#### `fn new(title: impl Into<Cow<'static, str>>) -> Self`

`title` は、メニューの一番上に出る名前。

#### `fn set_open_key(&mut self, keys: Key)`

メニューを開くボタンを変える。変えなければ SELECT。

使う人が設定で変えたボタンがあれば、そちらが優先される。

#### `fn set_theme(&mut self, theme: Theme)`

メニューとダイアログの色を変える。

#### `fn set_about(&mut self, text: impl Into<Cow<'static, str>>)`

「ツール」の中の「このプラグインについて」に出す文を決める。

#### `fn hide_tools(&mut self)`

「ツール」（メモリ検索、デバッガーなど）を出さないようにする。

#### `fn add_tools(&mut self)`

「ツール」の中身を、START で開くフォルダーではなく、このメニューに直接並べる。

解析用のプラグイン向け。`+=` と同じく、今ある項目の下に続く。`set_about`
を使うなら、先に呼んでおく。

#### `fn hide_greeting(&mut self)`

起動したときに、メニューの開き方を画面に出さないようにする。

#### `fn callback(&mut self, function: impl FnMut() + 'static)`

メニューの項目とは関係なく、常に毎フレーム呼ばれる関数を加える。

#### `fn run(self) -> !`

ゲームを始め、メニューとチートを動かし続ける。戻ることはない。

これを呼ぶまで、ゲームは最初の命令の手前で待っている。

### `MenuFolder`

項目をまとめるフォルダー。フォルダーの中にフォルダーを入れてもよい。

#### `fn new(name: impl Into<Cow<'static, str>>) -> Self`

#### `fn note(self, note: impl Into<Cow<'static, str>>) -> Self`

選んでいる間、下画面に出る説明。

### `MenuEntry`

メニューの項目1つ。

下の例では、「HPを固定」が ON の間、`keep_hp` が毎フレーム呼ばれる。「所持金を変更」は、A を押す
たびに `set_money` が1回呼ばれる。

```rust
menu += MenuEntry::new("HPを固定", keep_hp).note("HPが減らなくなります");
menu += MenuEntry::action("所持金を変更", set_money);

fn keep_hp(_: &mut MenuEntry) {
    Process::write16(0x0830_1234, 999);
}
```

#### `fn new(name: impl Into<Cow<'static, str>>, function: impl FnMut(&mut MenuEntry) + 'static) -> Self`

ON と OFF を切り替えるチート。ON の間、`function` が毎フレーム呼ばれる。

OFF にした直後にも、後始末のために1回だけ呼ばれる（`is_activated`
が `false` になっている）。`Process::patch` と
`Hook` は、その後で自動的に元へ戻るので、後始末は要らない。

#### `fn action(name: impl Into<Cow<'static, str>>, function: impl FnMut(&mut MenuEntry) + 'static) -> Self`

A を押すたびに `function` が1回呼ばれる項目。

この中で書き換えた命令は、自動では元に戻らない。

#### `fn note(self, note: impl Into<Cow<'static, str>>) -> Self`

選んでいる間、下画面に出る説明。

#### `fn settings(self, function: impl FnMut(&mut MenuEntry) + 'static) -> Self`

チートに設定を付ける。X を押すと `function` が1回呼ばれる。

#### `fn hotkey(self, name: impl Into<Cow<'static, str>>, keys: Key) -> Self`

使う人がメニューから変えられるボタンを加える。`name` は、メニューに出る説明。

変えたボタンは SD カードに保存され、次に起動したときも使われる。

```rust
menu += MenuEntry::new("瞬間移動", teleport)
    .hotkey("位置を覚える", Key::L | Key::DPadUp)
    .hotkey("移動する", Key::L | Key::DPadDown);

fn teleport(entry: &mut MenuEntry) {
    if Controller::is_key_pressed(entry.key(0)) {
        save_position();
    }
}
```

#### `fn key(&self, index: usize) -> Key`

`index` 番目（先頭が 0）のホットキーに、今割り当てられているボタン。

#### `fn is_activated(&self) -> bool`

ON になっているか。

#### `fn was_just_activated(&self) -> bool`

ON になってから最初の呼び出しか。

#### `fn enable(&mut self)`

ON にする。最初から ON にしておきたいときは、メニューに加える前に呼ぶ。

#### `fn disable(&mut self)`

OFF にする。

#### `fn set_name(&mut self, name: impl Into<Cow<'static, str>>)`

メニューに出る名前を変える。

#### `fn set_note(&mut self, note: impl Into<Cow<'static, str>>)`

下画面に出る説明を変える。

#### `fn hide(&mut self)`

メニューに出さないようにする。ON のチートは、隠しても動き続ける。

#### `fn show(&mut self)`

`hide` で隠した項目を、また出す。

### `Controller`

ボタンの状態を調べる。フックの中からも使える。

`Key::L | Key::A` のような組み合わせを渡すと、全てそろっているかを調べる。

スライドパッド・タッチ・ZL/ZR・Cスティックは、初めて調べた次のフレームから反応する。

#### `fn is_key_down(keys: Key) -> bool`

押されているか。

#### `fn is_key_pressed(keys: Key) -> bool`

このフレームで押されたか。

#### `fn is_key_released(keys: Key) -> bool`

このフレームで離されたか。

#### `fn circle_pad() -> (i32, i32)`

スライドパッドの傾き。右と上が正で、いっぱいに倒すと約155。

#### `fn c_stick() -> (i32, i32)`

Cスティックの傾き。New 3DS 以外では常に (0, 0)。

### `Key`

ボタン。`Key::L | Key::A` のように組み合わせられる。

#### `fn contains(self, other: Self) -> bool`

`other` のボタンを全て含むか。

- `A`
- `B`
- `Select`
- `Start`
- `DPadRight`
- `DPadLeft`
- `DPadUp`
- `DPadDown`
- `R`
- `L`
- `X`
- `Y`
- `ZL` — New 3DS だけにある。
- `ZR` — New 3DS だけにある。
- `Touchpad` — 下画面のどこかに触れている。
- `CStickRight` — Cスティックを右に倒している。New 3DS だけにある。
- `CStickLeft`
- `CStickUp`
- `CStickDown`
- `CPadRight` — スライドパッドを右に倒している。
- `CPadLeft`
- `CPadUp`
- `CPadDown`

### `Touch`

タッチの位置を調べる。フックの中からも使える。

初めて調べた次のフレームから反応する。

#### `fn is_down() -> bool`

下画面に触れているか。

#### `fn position() -> Option<(u32, u32)>`

触れている位置。左上が (0, 0) で、右下が (319, 239)。触れていなければ `None`。

## ゲームのメモリと命令

### `Process`

実行中のゲームを読み書きする。

存在しないアドレスを渡しても落ちない。読み込みは `None`、書き込みは `false` を返す。
下の例の後半は、`[[0x00800000] + 0x10] + 0x24` のように、ポインターをたどって書いている。

```rust
Process::write32(0x0830_1234, 999_999);

if let Some(player) = Process::read32(0x0080_0000)
    && let Some(status) = Process::read32(player + 0x10)
{
    Process::write16(status + 0x24, 999);
}
```

#### `read8`・`read16`・`read32`・`read64`・`read_float`

`Process::read32(address)` のように使います。`u8`〜`u64` と `f32` を読み、アドレスが無効なら `None` です。

#### `write8`・`write16`・`write32`・`write64`・`write_float`

`Process::write32(address, value)` のように使います。書けたら `true` です。命令を書き換えるときは、代わりに `patch` を使います。

#### `fn follow(address: u32, offsets: &[u32]) -> Option<u32>`

ポインターをたどった先のアドレス。途中のどこかが無効なら `None`。

`[[0x00800000] + 0x10] + 0x24` なら、次のように書く。

```rust
if let Some(address) = Process::follow(0x0080_0000, &[0x10, 0x24]) {
    Process::write16(address, 999);
}
```

#### `fn read_bytes(address: u32, size: usize) -> Option<Vec<u8>>`

`size` バイトを読む。途中までしか存在しなければ `None`。

#### `fn write_bytes(address: u32, bytes: &[u8]) -> bool`

まとめて書く。全てが存在する範囲でなければ、何も書かずに `false`。

#### `fn copy(from: u32, to: u32, size: usize) -> bool`

`from` から `to` へ `size` バイトを写す。範囲が重なっていてもよい。

#### `fn read_utf8(address: u32, size: usize) -> Option<String>`

半角の英数字や UTF-8 の文字列を読む。`size` バイトの欄の、最初の 0 までを返す。

#### `fn write_utf8(address: u32, size: usize, text: &str) -> bool`

`size` バイトの欄に UTF-8 で書く。入りきらない分は切り捨て、余った分は 0 で埋める。

#### `fn read_utf16(address: u32, length: usize) -> Option<String>`

日本語のゲームで多い、1文字が2バイトの文字列（UTF-16）を読む。

`length` 文字分の欄の、最初の 0 までを返す。

```rust
if let Some(name) = Process::read_utf16(0x0830_1300, 8) {
    OSD::notify(format!("{name} さん、こんにちは"));
}
```

#### `fn write_utf16(address: u32, length: usize, text: &str) -> bool`

`length` 文字分の欄に UTF-16 で書く。入りきらない分は切り捨て、余った分は 0 で埋める。

#### `fn is_mapped(address: u32, size: usize) -> bool`

`address` から `size` バイトが、全てゲームのメモリとして存在するか。

#### `fn patch(address: u32, instruction: u32) -> bool`

ゲームの命令を1つ書き換える。書き換えられたら `true`。

元の命令は自動で覚える。`MenuEntry::new` のチートの中で書き換えた
ものは、チートを切ると自動で元に戻る。毎フレーム呼んでも、変わっていなければ何もしない。

失敗した理由は、メニューでそのチートを選ぶと表示される。

#### `fn restore(address: u32) -> bool`

`patch` で書き換えた命令を元に戻す。戻すものがあれば `true`。

#### `fn find(pattern: &str) -> Option<u32>`

命令の並びから、ゲームのコードのアドレスを探す。`?` はどの16進数にも一致する。

別の場所を誤って書き換えないよう、2か所以上に一致したときも `None` になる。
コード全体を調べるので、毎フレームは呼ばないこと。

```rust
let address = Process::find("E92D4070 E1A04000 E59F?0?? EB??????");
```

#### `fn while_paused<R>(function: impl FnOnce() -> R) -> R`

ゲームを止めている間に `function` を呼ぶ。

いくつもの値を、ゲームに途中の状態を見せずに書き換えたいときに使う。

```rust
Process::while_paused(|| {
    Process::write_float(player, x);
    Process::write_float(player + 4, y);
});
```

#### `fn title_id() -> u64`

実行中のゲームのタイトルID。

### `Hook`

ゲームの関数を、自分の関数に差し替える。`static` に置いて使う。

差し替えた関数は、ゲームのスレッドの上で動く。値の受け渡しには `Global` を
使う。メニューやダイアログは操作できない。

```rust
static DAMAGE: Hook<extern "C" fn(u32, i32) -> i32> = Hook::new(on_damage);

extern "C" fn on_damage(player: u32, amount: i32) -> i32 {
    DAMAGE.original()(player, amount / 2)
}

fn half_damage(_: &mut MenuEntry) {
    DAMAGE.enable(0x0024_5678);
}
```

チートを切ると、自動で元の関数に戻る。

#### `fn new(replacement: F) -> Self`

#### `fn enable(&self, address: u32) -> bool`

`address` にある関数を差し替える。差し替えられたら `true`。

`MenuEntry::new` のチートの中で差し替えたものは、チートを切ると
自動で元に戻る。毎フレーム呼んでも、差し替え済みなら何もしない。

失敗した理由は、メニューでそのチートを選ぶと表示される。

#### `fn disable(&self)`

元の関数に戻す。

#### `fn original(&self) -> F`

差し替える前の関数。

### `Probe`

ゲームの好きな命令の直前に割り込む。`static` に置いて使う。

`Hook` が関数を丸ごと差し替えるのに対して、こちらは関数の途中にも割り込めて、
全てのレジスターを読み書きできる。登録した関数は、ゲームのスレッドの上で動く。

`00245690` に、弾を減らして保存する `strh r1, [r0, #0x24]` があるなら、保存する直前に数を変えられる。

```rust
static ON_SHOOT: Probe = Probe::new(|registers| registers.r[1] = 99);

fn infinite_ammo(_: &mut MenuEntry) {
    ON_SHOOT.enable(0x0024_5690);
}
```

チートを切ると、自動で元に戻る。

#### `fn new(action: fn(&mut Registers)) -> Self`

`action` を、割り込んだときに呼ぶ関数にする。

#### `fn enable(&self, address: u32) -> bool`

`address` にある命令の直前に割り込む。割り込めたら `true`。

`MenuEntry::new` のチートの中で使えば、チートを切ると自動で元に
戻る。毎フレーム呼んでも、割り込み済みなら何もしない。

失敗した理由は、メニューでそのチートを選ぶと表示される。

#### `fn disable(&self)`

割り込みをやめる。

### `Registers`

ゲームの命令が実行される直前の、レジスターの内容。

`Probe` に登録した関数が受け取る。書き換えると、ゲームに反映される。

- `s` — `s0`〜`s15`。小数の引数は、`s0` から順に入っている。
- `cpsr` — 比較の結果など。
- `sp` — スタックの位置。読むだけで、変えてもゲームには反映されない。
- `r` — `r0`〜`r12`。整数やポインターの引数は、`r0`〜`r3` に入っている。
- `lr` — 関数の戻り先。
- `pc` — これから実行する命令のアドレス。変えると、その命令を実行せずに、変えた先から続ける。

### `Global`

値を1つ入れておく `static`。C++ の `static int x = 0;` の代わりに使う。

フックの中（ゲームのスレッド）からも読み書きできる。

```rust
static SPEED: Global<f32> = Global::new(1.0);

SPEED.set(SPEED.get() * 2.0);
```

#### `fn new(value: T) -> Self`

#### `fn get(&self) -> T`

#### `fn set(&self, value: T)`

## 画面と入力

### `OSD`

ゲーム中の画面に、文字や図形を重ねて出す。フックの中からも使える。

`text` などは、チートの中で毎フレーム呼ぶと、ON の間だけ出続ける。

```rust
OSD::notify("保存しました");
OSD::notify_color("壁抜け ON", Color::Green);

fn show_position(_: &mut MenuEntry) {
    if let Some(x) = Process::read_float(0x0830_1240) {
        OSD::text(4, 4, format!("X: {x:.1}"));
    }
}
```

#### `fn notify(text: impl Into<Cow<'static, str>>)`

上画面の右下に、約3秒間お知らせを出す。

同じ文がもう出ていれば、出す時間を延ばすだけにする。

#### `fn notify_color(text: impl Into<Cow<'static, str>>, color: Color)`

文字の色を選んで、`notify` と同じお知らせを出す。

#### `fn text(x: u32, y: u32, text: impl Into<Cow<'static, str>>)`

上画面に1行の文字を出す。出し続けるには、毎フレーム呼ぶ。

`x` は左端から（0〜399）、`y` は上端から（0〜239）の位置。`y` は4の倍数に切り捨てる。

#### `fn draw_text(screen: Screen, x: u32, y: u32, text: impl Into<Cow<'static, str>>, color: Color)`

画面と色を選んで、`text` と同じ文字を出す。

```rust
OSD::draw_text(Screen::Bottom, 4, 4, "右手: 剣", Color::Yellow);
```

#### `fn draw_box(screen: Screen, x: u32, y: u32, width: u32, height: u32, color: Color)`

長方形を塗りつぶす。出し続けるには、毎フレーム呼ぶ。

`y` と `height` は4の倍数に丸める。後から同じ場所に文字を出すと、上に重なる。
残りの体力を棒で見せるには、次のように書く。

```rust
OSD::draw_box(Screen::Top, 4, 4, 100, 8, Color::DarkGray);
OSD::draw_box(Screen::Top, 4, 4, hp * 100 / max_hp, 8, Color::Green);
```

#### `fn fps() -> u32`

ゲームが1秒間に画面を描き替えた回数（最大60）。1秒ごとに更新される。

呼ばれている間だけ数えるので、最初の1秒間は 0 を返す。

#### `fn load() -> u32`

プラグインが1フレームに使った時間（マイクロ秒）。1秒ごとに平均し直す。

1フレームは約16,700マイクロ秒。

### `Screen`

上下どちらの画面に出すか。

`Top`・`Bottom`

### `Color`

文字や図形の色。`Color::rgb(255, 128, 0)` のように、好きな色も作れる。

#### `fn rgb(red: u8, green: u8, blue: u8) -> Self`

赤・緑・青の強さ（それぞれ 0〜255）から作る。

`Black`・`White`・`Gray`・`DarkGray`・`Red`・`Green`・`Blue`・`Yellow`・`Orange`・`Pink`・`Purple`・`Cyan`

### `MessageBox`

ゲームを止めて、文を画面に出す。

```rust
MessageBox::show("保存しました");
MessageBox::show(format!("残り {count} 個です"));

if MessageBox::yes_no("全て消しますか？") {
    clear_items();
}
```

#### `fn show(text: impl AsRef<str>)`

文を出し、閉じられるまで待つ。入りきらない文は、上下でスクロールできる。

#### `fn yes_no(text: impl AsRef<str>) -> bool`

文を出し、「はい」が選ばれたら `true` を返す。

### `Keyboard`

ゲームを止めて、値を入力してもらう。取り消されたときは `None` を返す。

ボタンでも、下画面のキーに触れても入力できる。

```rust
if let Some(money) = Keyboard::new("所持金").max(999_999).open() {
    Process::write32(0x0830_1234, money);
}

if let Some(name) = Keyboard::new("名前").max_length(6).open_text() {
    Process::write_utf16(0x0830_1300, 6, &name);
}

if let Some(choice) = Keyboard::new("速さ").choose(&["ふつう", "2倍", "4倍"]) {
    SPEED.set([1.0, 2.0, 4.0][choice]);
}
```

#### `fn new(title: impl Into<Cow<'static, str>>) -> Self`

#### `fn max(self, max: u32) -> Self`

入力できる整数の上限。

#### `fn max_length(self, max_length: usize) -> Self`

入力できる文字数の上限。指定しなければ40文字。

#### `fn initial(self, value: impl Display) -> Self`

最初から入れておく値。

#### `fn open(self) -> Option<u32>`

10進数の整数を入力してもらう。

#### `fn open_hex(self) -> Option<u32>`

16進数の整数を入力してもらう。

#### `fn open_float(self) -> Option<f32>`

小数を入力してもらう。

#### `fn open_text(self) -> Option<String>`

文字を入力してもらう。ひらがな・カタカナ・英数字・記号を使える。

#### `fn choose(self, options: &[&str]) -> Option<usize>`

選択肢を並べ、選ばれた番号（先頭が 0）を返す。

#### `fn choose_from(self, selected: usize, options: &[&str]) -> Option<usize>`

`choose` と同じ。最初に `selected` 番目を選んでおく。

### `Theme`

メニューとダイアログの色。変えたいところだけを指定できる。

```rust
menu.set_theme(Theme { background: Color::rgb(0, 0, 64), ..Theme::DEFAULT });
```

- `background` — 背景。背景画像があるときは使われない。
- `text`
- `frame` — 枠線と区切り線。
- `selection` — 選んでいる項目の背景。
- `hint` — 補足の文字と、ボタンの枠。
- `DEFAULT`

## ファイルと時刻など

### `File`

SD カードのファイル。

`"money.txt"` のように書くと、プラグインのフォルダーの中になる。SD カードの先頭からの場所は
`"/folder/money.txt"` のように `/` で始める。書くときに必要なフォルダーは、自動で作る。

```rust
File::write("money.txt", format!("{money}"));

if let Some(text) = File::read_text("money.txt") {
    OSD::notify(text);
}
```

プラグインのフォルダーは `/luma/plugins/<タイトルID>/`。`default.3gx` として置いたときも、
ゲームごとに分かれる。そこにないファイルは、`default.3gx` と同じフォルダーからも探す。

フックの中では使えない。

#### `fn read(path: &str) -> Option<Vec<u8>>`

全て読む。ファイルがないか、メモリに入りきらなければ `None`。

#### `fn read_text(path: &str) -> Option<String>`

文字として全て読む。ファイルがなければ `None`。

UTF-8 として正しくない部分は `�` になる。先頭の目印（BOM）は取り除く。

#### `fn write(path: &str, content: impl AsRef<[u8]>) -> bool`

ファイルの内容を `content` にする。書けたら `true`。

#### `fn append(path: &str, content: impl AsRef<[u8]>) -> bool`

ファイルの最後に書き足す。なければ作る。書けたら `true`。

#### `fn exists(path: &str) -> bool`

#### `fn remove(path: &str) -> bool`

消す。消せたら `true`。

#### `fn rename(from: &str, to: &str) -> bool`

名前や場所を変える。変えられたら `true`。

#### `fn open(path: &str) -> Option<Self>`

少しずつ読むために開く。ファイルがなければ `None`。

#### `fn create(path: &str) -> Option<Self>`

少しずつ書くために、空のファイルを作る。すでにあれば中身を消す。

#### `fn size(&self) -> u32`

大きさ（バイト）。

#### `fn read_at(&self, offset: u32, buffer: &mut [u8]) -> Option<usize>`

`offset` から `buffer` に読み、読めたバイト数を返す。

ファイルの終わりに達すると、`buffer` より少なくなる。

#### `fn write_at(&self, offset: u32, content: &[u8]) -> bool`

`offset` から書く。全て書けたら `true`。

### `Directory`

SD カードのフォルダー。場所の書き方は `File` と同じ。

#### `fn list(path: &str) -> Option<Vec<DirectoryEntry>>`

中身を、フォルダー、ファイルの順に、それぞれ名前順で返す。フォルダーがなければ `None`。

#### `fn exists(path: &str) -> bool`

#### `fn create(path: &str) -> bool`

途中のフォルダーも含めて作る。すでにあれば何もしない。できていれば `true`。

#### `fn remove(path: &str) -> bool`

空のフォルダーを消す。消せたら `true`。

### `DirectoryEntry`

フォルダーの中身1つ。

- `name`
- `is_directory`
- `size` — ファイルの大きさ（バイト）。

### `DateTime`

本体に設定されている日時。

```rust
let now = DateTime::now();
OSD::notify(format!("{}時{}分です", now.hour, now.minute));
log!("{now}");
```

`{now}` は、`2026-12-24 21:05:09` のようになる。

#### `fn now() -> Self`

- `year`
- `month` — 1〜12。
- `day` — 1〜31。
- `hour` — 0〜23。
- `minute`
- `second`

### `Clock`

経過時間を測る。

```rust
let clock = Clock::new();
search_items();
log!("{}ミリ秒かかった", clock.elapsed());
```

#### `fn new() -> Self`

測り始める。

#### `fn elapsed(&self) -> u32`

測り始めてからの時間（ミリ秒）。

#### `fn restart(&mut self) -> u32`

経過時間を返し、測り直す。

### `Random`

予測しにくい数を作る。暗号など、当てられると困る用途には使えない。

フックの中からも使える。

#### `fn range(range: RangeInclusive<u32>) -> u32`

`range` の中の整数。`Random::range(1..=6)` なら 1 から 6 のどれか。

### `sleep`

`fn sleep(milliseconds: u32)`

指定した時間（ミリ秒）だけ待つ。その間は、メニューも他のチートも動かない。

### `log!`

ログを1行出力する。Luma3DS の GDB スタブなどから見える。

ヒープを使わないので、フックの中やヒープの操作中でも呼べる。
