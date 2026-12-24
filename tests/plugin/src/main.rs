#![no_std]
#![no_main]

use core::ffi::c_void;

use r3f::*;

plugin! {
    title: "テスト用プラグイン",
    author: "R3F",
    summary: "自動テスト",
    targets: [0x0004000000086300, 0x0004000000086400],
}

const LOOPS: u32 = 0x0800_0000;
const PLAYER: u32 = 0x0800_0010;
const COINS: u32 = 0x0800_0100;
const FRAMES: u32 = 0x0800_0104;
const SPEED: u32 = 0x0800_0108;
const HOOK_TARGET: u32 = 0x0800_0200;
const ASKS_FIRST: u32 = 0x0800_0204;
const COMMAND: u32 = 0x0800_0208;
const FPS_RESULT: u32 = 0x0800_020C;
const LOAD_RESULT: u32 = 0x0800_0210;
const GREETS: u32 = 0x0800_0214;
const PROBE_KIND: u32 = 0x0800_0218;
const INPUTS: u32 = 0x0800_0220;
const PROBE_RESULT: u32 = 0x0800_0280;
const WALL_CHECK: u32 = 0x0010_0300;
const VERSION: u32 = 0x0010_0380;
const SPEED_CODE: u32 = 0x0010_03A0;
const DAMAGE_CODE: u32 = 0x0010_0200;

const MOV_R0_0: u32 = 0xE3A0_0000;
const MOV_R0_2: u32 = 0xE3A0_0002;
const NOP: u32 = 0xE320_F000;

fn main() {
    log!("ゲーム開始前: 周回数 {:?}", Process::read32(LOOPS));
    log!("タイトルID {:016X}", Process::title_id());
    Process::patch(VERSION, MOV_R0_2);
    if Process::read32(ASKS_FIRST) == Some(1) {
        log!("起動前の返事: {}", MessageBox::yes_no("始めますか？"));
    }

    let mut menu = PluginMenu::new("テスト用プラグイン");
    if Process::read32(GREETS) != Some(1) {
        menu.hide_greeting();
    }
    menu.callback(count_frames);
    menu.callback(run_command);
    menu += MenuEntry::new("ダメージ半減", half_damage).note("受けるダメージの計算を差し替えます");
    menu += MenuEntry::new("壁抜け", no_clip);
    menu += MenuEntry::new("壁抜け（別の方法）", no_clip_by_nop);
    menu += MenuEntry::new("HPを固定", keep_hp);
    menu += MenuEntry::new("必ず失敗する", fails).note("失敗した理由がここに出ます");
    menu += MenuEntry::action("コインを変更", set_coins);
    menu += MenuEntry::action("コインを0にする", clear_coins);
    menu += MenuEntry::new("速度", keep_speed).settings(choose_speed);

    let mut others = MenuFolder::new("その他").note("ふだん使わない項目です");
    others += MenuEntry::action("わざとパニックする", |_| panic!("わざと失敗 (deliberate)"));
    others += MenuEntry::action("大量のメモリを使う", exhaust_memory);
    others += MenuEntry::new("指定した関数をフック", hook_requested);
    others += MenuEntry::new("ゲーム中に知らせる", notify_once);
    others += MenuEntry::new("メモリをほとんど使う", fill_memory);
    others += MenuEntry::action("16進数と小数", other_numbers);
    others += MenuEntry::new("ダメージを知らせる", report_damage);
    others += MenuEntry::action("名前を付ける", type_name);
    others += MenuEntry::new("ホットキー", use_hotkeys)
        .hotkey("増やす", Key::L | Key::DPadUp)
        .hotkey("減らす", Key::L | Key::DPadDown)
        .settings(|_| log!("作者の設定"));
    let mut many = MenuFolder::new("たくさんの項目");
    for index in 0..20 {
        many += MenuEntry::new(format!("項目 {index}"), |_| {});
    }
    others += many;
    others += MenuEntry::new("指定した命令に割り込む", probe_requested);
    menu += others;

    menu.run();
}

fn count_frames() {
    let frames = Process::read32(FRAMES).unwrap_or(0);
    Process::write32(FRAMES, frames + 1);
    Process::write32(LOAD_RESULT, OSD::load());
}

fn run_command() {
    match Process::read32(COMMAND) {
        Some(20) => return report_inputs(),
        Some(30) => use_files(),
        Some(31) => use_big_files(),
        Some(32) => fail_with_files(),
        Some(40) => use_text(),
        Some(50) => log!("{}", unsafe { (0x0000_1234 as *const u32).read_volatile() }),
        Some(1) => OSD::notify("保存しました"),
        Some(2) => {
            for number in 1..=7 {
                OSD::notify_color(format!("通知 {number}"), Color::Green);
            }
        }
        Some(3) => return OSD::text(4, 5, "ずっと同じ文字"),
        Some(4) => return OSD::text(4, 4, format!("{:5}", Process::read32(FRAMES).unwrap_or(0))),
        Some(5) => return OSD::notify("毎フレーム呼ぶ"),
        Some(7) => return OSD::draw_text(Screen::Bottom, 0, 5, "ずっと同じ文字", Color::Yellow),
        Some(8) => {
            OSD::text(4, 4, "いち");
            OSD::text(4, 14, "に");
            return OSD::text(4, 24, "さん");
        }
        Some(9) => {
            let frames = Process::read32(FRAMES).unwrap_or(0);
            OSD::draw_box(Screen::Top, 20, 40, 100, 16, Color::DarkGray);
            OSD::draw_box(Screen::Top, 20, 40, frames % 101, 16, Color::Green);
            return OSD::text(40, 40, "HP");
        }
        Some(6) => {
            Process::write32(FPS_RESULT, OSD::fps());
            return OSD::text(1000, 1000, format!("{} FPS {}us", OSD::fps(), OSD::load()));
        }
        _ => return,
    }
    Process::write32(COMMAND, 0);
}

fn use_files() {
    log!("書く {}", File::write("記録/a.txt", "いち"));
    log!("足す {} {}", File::append("記録/a.txt", "に"), File::append("新しい.txt", "1"));
    log!("読む {:?}", File::read_text("記録/a.txt"));
    log!("短く書き直す {} {:?}", File::write("記録/a.txt", "x"), File::read("記録/a.txt"));
    log!("空 {} {:?}", File::write("空.txt", ""), File::read("空.txt"));
    log!("ない {:?} {} {}", File::read("ない.txt"), File::exists("ない.txt"), File::exists("空.txt"));
    log!("変える {} {}", File::rename("空.txt", "記録/空.txt"), File::rename("ない.txt", "b.txt"));
    log!("消す {} {}", File::remove("新しい.txt"), File::remove("新しい.txt"));
    log!("作る {} {}", Directory::create("/x/y/z"), Directory::create("/x/y/z"));
    log!("フォルダー {} {}", Directory::exists("/x/y"), Directory::exists("/y"));
    log!("消す {} {}", Directory::remove("/x/y"), Directory::remove("/x/y/z"));
    for entry in Directory::list("").unwrap_or_default() {
        log!("中身 {} {} {}", entry.name, entry.is_directory, entry.size);
    }
    log!(
        "一覧 {:?} {}",
        Directory::list("ない"),
        Directory::list("/多い").map_or(0, |entries| entries.len())
    );
    log!("共有 {:?}", File::read_text("shared.txt"));
}

fn use_text() {
    const PLACE: u32 = 0x0800_4000;
    const END: u32 = 0x0810_0000;
    log!(
        "書く {} {}",
        Process::write_utf16(PLACE, 6, "あい😀うえ"),
        Process::write_utf8(PLACE + 16, 8, "ab日本語")
    );
    log!("読む {:?} {:?}", Process::read_utf16(PLACE, 6), Process::read_utf8(PLACE + 16, 8));
    log!("短い {:?}", Process::read_utf16(PLACE, 1));
    log!("写す {} {:?}", Process::copy(PLACE, PLACE + 2, 8), Process::read_bytes(PLACE, 12));
    log!("端 {} {}", Process::write_bytes(END - 4, &[1; 4]), Process::write_bytes(END - 4, &[2; 5]));
    log!("端 {:?} {:?}", Process::read_bytes(END - 4, 4), Process::read_bytes(END - 4, 5));
    Process::write32(PLACE + 0x100, PLACE + 0x200);
    Process::write32(PLACE + 0x210, PLACE + 0x300);
    log!("たどる {:X?}", Process::follow(PLACE + 0x100, &[0x10, 0x24]));
    log!("たどれない {:?}", Process::follow(PLACE + 0x100, &[0x20, 0x24, 4]));
    let clock = Clock::new();
    sleep(100);
    log!("時計 {} {}", DateTime::now(), (90..150).contains(&clock.elapsed()));
}

fn use_big_files() {
    const SIZE: u32 = 3 * 1024 * 1024;
    let mut buffer = vec![0; 64 * 1024];
    let Some(file) = File::create("/big.bin") else { return log!("作れない") };
    for offset in (0..SIZE).step_by(buffer.len()) {
        buffer.fill((offset >> 16) as u8);
        assert!(file.write_at(offset, &buffer));
    }
    log!("大きさ {} 全て {:?}", file.size(), File::read("/big.bin").is_some());
    let count = file.read_at(SIZE - 10, &mut buffer);
    log!("端 {count:?} {:?}", &buffer[..12]);
}

fn fail_with_files() {
    log!("書けない {}", File::write("/full.txt", "abc"));
}

fn report_inputs() {
    let (touch_x, touch_y) = Touch::position().unwrap_or((0xFFFF, 0xFFFF));
    let (pad_x, pad_y) = Controller::circle_pad();
    let (stick_x, stick_y) = Controller::c_stick();
    let keys = [Key::ZL, Key::ZR, Key::CPadLeft, Key::CStickUp, Key::Touchpad, Key::A];
    let held = keys.iter().fold(0, |held, key| held << 1 | u32::from(Controller::is_key_down(*key)));
    static LAST: Global<u32> = Global::new(0);
    if held != LAST.get() {
        LAST.set(held);
        log!("入力 {held:06b} パッド ({pad_x}, {pad_y}) タッチ {:?}", Touch::position());
    }
    let values = [touch_x, touch_y, pad_x as u32, pad_y as u32, stick_x as u32, stick_y as u32, held];
    for (value, address) in values.into_iter().zip((INPUTS..).step_by(4)) {
        Process::write32(address, value);
    }
}

fn type_name(entry: &mut MenuEntry) {
    static LENGTH: Global<u32> = Global::new(5);
    let keyboard = Keyboard::new("名前").max_length(LENGTH.get() as usize).initial("あ");
    match keyboard.open_text() {
        Some(name) => {
            log!("名前 {name}");
            entry.set_note(format!("今の名前は「{name}」です"));
        }
        None => log!("やめた"),
    }
}

fn use_hotkeys(entry: &mut MenuEntry) {
    let coins = Process::read32(COINS).unwrap_or(0);
    if Controller::is_key_pressed(entry.key(0)) {
        Process::write32(COINS, coins + 1);
    }
    if Controller::is_key_pressed(entry.key(1)) {
        Process::write32(COINS, coins.saturating_sub(1));
    }
}

static REPORT: Hook<extern "C" fn(i32, i32) -> i32> = Hook::new(on_damage_reported);

extern "C" fn on_damage_reported(amount: i32, bonus: i32) -> i32 {
    OSD::notify(format!("ダメージ {amount}"));
    REPORT.original()(amount, bonus)
}

fn report_damage(_: &mut MenuEntry) {
    REPORT.enable(DAMAGE_CODE);
}

static DAMAGE: Hook<extern "C" fn(i32, i32) -> i32> = Hook::new(on_damage);

extern "C" fn on_damage(amount: i32, bonus: i32) -> i32 {
    DAMAGE.original()(amount / 2, bonus)
}

fn half_damage(entry: &mut MenuEntry) {
    static ADDRESS: Global<u32> = Global::new(0);
    if entry.was_just_activated() {
        ADDRESS.set(Process::find("E59F20?? E92D4010 E1A04080 E0840001").unwrap_or(0));
    }
    DAMAGE.enable(ADDRESS.get());
}

fn no_clip(_: &mut MenuEntry) {
    Process::patch(WALL_CHECK, MOV_R0_0);
}

fn no_clip_by_nop(entry: &mut MenuEntry) {
    if entry.was_just_activated() {
        Process::patch(WALL_CHECK, NOP);
    }
    if !entry.is_activated() {
        Process::restore(WALL_CHECK);
    }
}

fn keep_hp(_: &mut MenuEntry) {
    if let Some(player) = Process::read32(PLAYER)
        && let Some(status) = Process::read32(player + 0x20)
    {
        Process::write16(status + 4, 999);
    }
}

fn fails(entry: &mut MenuEntry) {
    if entry.was_just_activated() {
        Process::patch(0x3000_0000, NOP);
    }
}

fn set_coins(_: &mut MenuEntry) {
    if let Some(coins) = Keyboard::new("コイン").max(999).open() {
        Process::write32(COINS, coins);
    }
}

fn clear_coins(_: &mut MenuEntry) {
    if MessageBox::yes_no("コインを0にしますか？\n元には戻せません。") {
        Process::write32(COINS, 0);
    }
}

static MULTIPLIER: Global<f32> = Global::new(1.0);

fn keep_speed(_: &mut MenuEntry) {
    Process::write_float(SPEED, 2.5 * MULTIPLIER.get());
}

fn choose_speed(entry: &mut MenuEntry) {
    const CHOICES: [(&str, f32); 3] = [("ふつう", 1.0), ("2倍", 2.0), ("4倍", 4.0)];
    if let Some(choice) = Keyboard::new("速度").choose(&CHOICES.map(|(name, _)| name)) {
        let (name, multiplier) = CHOICES[choice];
        MULTIPLIER.set(multiplier);
        Process::patch(SPEED_CODE, MOV_R0_0 + choice as u32);
        entry.set_name(format!("速度（{name}）"));
    }
}

fn exhaust_memory(_: &mut MenuEntry) {
    let mut blocks = Vec::new();
    loop {
        blocks.push(vec![0_u8; 256 * 1024]);
    }
}

fn fill_memory(entry: &mut MenuEntry) {
    const BLOCK: usize = 64 * 1024;
    entry.disable();
    let spare = Vec::<u8>::with_capacity(BLOCK);
    let mut block = Vec::<u8>::new();
    while block.try_reserve_exact(BLOCK).is_ok() {
        core::mem::forget(core::mem::take(&mut block));
    }
    drop(spare);
}

static PASS_THROUGH: Hook<extern "C" fn(u32, u32) -> u32> = Hook::new(pass_through);

extern "C" fn pass_through(a: u32, b: u32) -> u32 {
    PASS_THROUGH.original()(a, b)
}

fn hook_requested(_: &mut MenuEntry) {
    PASS_THROUGH.enable(Process::read32(HOOK_TARGET).unwrap_or(0));
}

static RECORDER: Probe = Probe::new(|registers| {
    let hits = Process::read32(PROBE_RESULT).unwrap_or(0);
    let Registers { s, cpsr, sp, r, lr, pc, .. } = *registers;
    let values = [hits + 1, pc, cpsr, sp, lr, s[0].to_bits(), s[15].to_bits()].into_iter().chain(r);
    for (address, value) in (PROBE_RESULT..).step_by(4).zip(values) {
        Process::write32(address, value);
    }
    let half = core::hint::black_box(1.0_f32) / core::hint::black_box(2.0);
    assert!(half == 0.5);
    match Process::read32(PROBE_KIND) {
        Some(1) => registers.r[0] = 500,
        Some(2) => registers.s[0] = 2.5,
        Some(3) => registers.pc += 4,
        _ => {}
    }
});

fn probe_requested(_: &mut MenuEntry) {
    RECORDER.enable(Process::read32(HOOK_TARGET).unwrap_or(0));
}

fn notify_once(entry: &mut MenuEntry) {
    if entry.is_activated() {
        MessageBox::show("ゲーム中のお知らせ");
        sleep(100);
        log!("閉じた");
        entry.disable();
    }
}

fn other_numbers(_: &mut MenuEntry) {
    log!("{:X?}", Keyboard::new("アドレス").open_hex());
    log!("{:?}", Keyboard::new("倍率").open_float());
}

#[used]
static MOVE_ROUTINES: [unsafe extern "C" fn(*mut c_void, *const c_void, usize) -> *mut c_void; 2] =
    [memcpy, memmove];
#[used]
static OTHER_ROUTINES: (
    unsafe extern "C" fn(*mut c_void, i32, usize) -> *mut c_void,
    unsafe extern "C" fn(*const c_void, *const c_void, usize) -> i32,
) = (memset, memcmp);

unsafe extern "C" {
    fn memcpy(destination: *mut c_void, source: *const c_void, size: usize) -> *mut c_void;
    fn memmove(destination: *mut c_void, source: *const c_void, size: usize) -> *mut c_void;
    fn memset(destination: *mut c_void, value: i32, size: usize) -> *mut c_void;
    fn memcmp(left: *const c_void, right: *const c_void, size: usize) -> i32;
}
