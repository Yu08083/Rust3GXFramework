use core::panic::PanicInfo;
use core::sync::atomic::{AtomicBool, Ordering};

use crate::gfx;
use crate::plugin::PluginHeader;
use crate::sync::is_plugin_thread;
use crate::sys::loader::{Events, show_error};
use crate::sys::svc;
use crate::{frame, osd, pause};

#[panic_handler]
fn panic(info: &PanicInfo<'_>) -> ! {
    crate::log!("{info}");
    if !is_plugin_thread() {
        show(info);
        svc::break_process();
    }

    static IS_PANICKING: AtomicBool = AtomicBool::new(false);
    if IS_PANICKING.swap(true, Ordering::Relaxed) {
        svc::exit_thread();
    }
    osd::hide();
    gfx::release();
    pause::force_resume();
    show(info);

    let events = Events::connect(PluginHeader::get());
    loop {
        svc::sleep_thread(50_000_000);
        if let Some(events) = &events {
            frame::respond(events);
        }
    }
}

fn show(info: &PanicInfo<'_>) {
    show_error(c"R3F plugin error", format_args!("{info}\n\nThe plugin has stopped."));
}

#[unsafe(no_mangle)]
extern "C" fn _Unwind_Resume() -> ! {
    svc::break_process()
}
