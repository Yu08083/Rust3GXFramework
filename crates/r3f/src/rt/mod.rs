mod memory_routines;
mod panic;
mod start;

use core::sync::atomic::{AtomicU32, Ordering};

use crate::plugin::PluginHeader;
use crate::sync::PLUGIN_THREAD_MARK;
use crate::sys::{Handle, Result, emulator, svc};
use crate::{exception, frame, heap, sync};

unsafe extern "Rust" {
    fn r3f_plugin_main();
}

const STACK_WORDS: usize = 32 * 1024 / 4;

#[repr(C, align(8))]
struct Stack([AtomicU32; STACK_WORDS]);

static STACK: Stack = Stack([const { AtomicU32::new(0) }; STACK_WORDS]);
const STACK_GUARD: u32 = 0x57AC_C0DE;

extern "C" fn boot() {
    let plugin = PluginHeader::get();
    unsafe {
        heap::HEAP.0.lock().add_region(plugin.heap_address as usize, plugin.heap_size as usize);
    }
    if let Err(error) = launch() {
        crate::log!("プラグインを開始できません: {error}");
    }
}

fn launch() -> Result<()> {
    const PREPARATION_LIMIT_NS: i64 = 10_000_000_000;

    emulator::detect();
    exception::remember_main_thread();
    sync::init()?;
    STACK.0[0].store(STACK_GUARD, Ordering::Relaxed);
    let ready = svc::create_event()?;
    create_plugin_thread(ready)?;
    if svc::wait_synchronization(ready, PREPARATION_LIMIT_NS).is_ok() {
        svc::close_handle(ready);
    }
    Ok(())
}

fn create_plugin_thread(ready: Handle) -> Result<()> {
    const PRIORITY: i32 = 0x19;
    const FALLBACK_PRIORITY: i32 = 0x2F;

    let stack_top = (&raw const STACK) as usize + size_of::<Stack>();
    let create = |priority| {
        let entry = start::thread_entry;
        unsafe { svc::create_thread(entry, ready.0, stack_top, priority, svc::DEFAULT_PROCESSOR) }
    };
    create(PRIORITY).or_else(|_| create(FALLBACK_PRIORITY)).map(drop)
}

extern "C" fn plugin_thread(ready: Handle) -> ! {
    unsafe { svc::thread_local_storage().write_volatile(PLUGIN_THREAD_MARK) };
    exception::protect_plugin_thread();
    frame::init(ready);
    unsafe { r3f_plugin_main() };

    frame::start_game();
    loop {
        frame::wait();
    }
}

pub(crate) fn check_stack() {
    assert!(STACK.0[0].load(Ordering::Relaxed) == STACK_GUARD, "stack overflow");
}
