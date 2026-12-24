#![no_std]
#![no_main]

use core::arch::{asm, global_asm};
use core::ffi::c_void;

global_asm!(
    r#"
    .section .text.fixed, "ax"
    .global _start
_start:
    nop
    nop
    b {main}

    .org _start + 0x200     @ int damage(int amount, int bonus)
damage:
    ldr   r2, 1f
    push  {{r4, lr}}
    lsl   r4, r0, #1
    add   r0, r4, r1
    add   r0, r0, r2
    pop   {{r4, pc}}
1:  .word 0x1234

    .org _start + 0x300     @ int wall_check()
    mov   r0, #1
    bx    lr

    .org _start + 0x380     @ int version()
    mov   r0, #1
    bx    lr

    .org _start + 0x3A0     @ int speed()
    mov   r0, #1
    bx    lr
    .org _start + 0x400
"#,
    main = sym main,
);

const LOOPS: *mut u32 = 0x0800_0000 as *mut u32;
const RESULT: *mut u32 = 0x0800_0004 as *mut u32;
const HEAP_SIZE: u32 = 0x10_0000;
const WIDTHS: [usize; 2] = [400, 320];
const HEIGHT: usize = 240;
const BYTES_PER_PIXEL: usize = 3;

extern "C" fn main() -> ! {
    control_memory(3, LOOPS as u32, HEAP_SIZE);
    let sizes = WIDTHS.map(|width| (width * HEIGHT * BYTES_PER_PIXEL) as u32);
    let buffers =
        sizes.map(|size| [(); 2].map(|()| control_memory(0x10003, 0, size.next_multiple_of(0x1000))));

    let gsp = Gsp::connect();
    let mut time = 0;
    loop {
        unsafe {
            LOOPS.write_volatile(LOOPS.read_volatile().wrapping_add(1));
            RESULT.write_volatile(damage(100, 7));
        }
        time += 1;
        let back = time & 1;
        for (screen, width) in WIDTHS.into_iter().enumerate() {
            let buffer = buffers[screen][back] as *mut u8;
            draw(buffer, width, time);
            gsp.present(screen, back as u32, buffer as u32);
        }
        gsp.wait_for_update();
    }
}

fn damage(amount: i32, bonus: i32) -> u32 {
    let function = 0x0010_0200 as *const ();
    let function: extern "C" fn(i32, i32) -> u32 = unsafe { core::mem::transmute(function) };
    core::hint::black_box(function)(amount, bonus)
}

fn draw(buffer: *mut u8, width: usize, time: usize) {
    for x in 0..width {
        let is_bar = (x + width - time * 2 % width) % width < 24;
        let [blue, green, red] =
            if is_bar { [40, 160, 240] } else { [150, 60 + (x / 16 % 2) as u8 * 20, 30] };
        let column = unsafe { core::slice::from_raw_parts_mut(buffer.add(x * HEIGHT * 3), HEIGHT * 3) };
        column.as_chunks_mut().0.fill([blue, green, red]);
    }
}

struct Gsp {
    event: u32,
    shared: *mut u32,
    thread: usize,
}

impl Gsp {
    fn connect() -> Self {
        let srv = connect_to_port(c"srv:");
        request(srv, &[0x0001_0002, 0x20, 0]);
        let name = u64::from_le_bytes(*b"gsp::Gpu");
        let gsp = request(srv, &[0x0005_0100, name as u32, (name >> 32) as u32, 8, 0])[3];
        request(gsp, &[0x0016_0042, 0, 0, 0xFFFF_8001]);
        let event = svc::<0x17>([0, 0, 0, 0, 0])[1];
        let reply = request(gsp, &[0x0013_0042, 1, 0, event]);
        const SHARED: u32 = 0x1000_2000;
        check(svc::<0x1F>([reply[4], SHARED, 3, 1 << 28, 0])[0]);
        request(gsp, &[0x000B_0040, 0]);
        Self { event, shared: SHARED as *mut u32, thread: reply[2] as usize }
    }

    fn present(&self, screen: usize, index: u32, buffer: u32) {
        const RGB8: u32 = 1;
        const FLAT: u32 = 1 << 6;
        let stride = (HEIGHT * BYTES_PER_PIXEL) as u32;
        let mode = if screen == 0 { RGB8 | FLAT } else { RGB8 };
        unsafe {
            let header = self.shared.add((0x200 + self.thread * 0x80 + screen * 0x40) / 4);
            let entry = header.read_volatile() & 0xFF ^ 1;
            let info = [index, buffer, buffer, stride, mode, index, 0];
            for (at, word) in info.into_iter().enumerate() {
                header.add(1 + entry as usize * 7 + at).write_volatile(word);
            }
            header.write_volatile(1 << 8 | entry);
        }
    }

    fn wait_for_update(&self) {
        svc::<0x24>([self.event, 0, u32::MAX, i32::MAX as u32, 0]);
        unsafe { self.shared.add(self.thread * 0x40 / 4).write_volatile(0) };
    }
}

fn svc<const N: u32>([mut r0, mut r1, mut r2, mut r3, mut r4]: [u32; 5]) -> [u32; 5] {
    unsafe {
        asm!(
            "svc #{number}",
            number = const N,
            inlateout("r0") r0,
            inlateout("r1") r1,
            inlateout("r2") r2,
            inlateout("r3") r3,
            inlateout("r4") r4,
            lateout("r12") _,
        );
    }
    [r0, r1, r2, r3, r4]
}

fn check(result: u32) {
    if result >> 31 != 0 {
        svc::<0x3C>([0; 5]);
    }
}

fn control_memory(operation: u32, address: u32, size: u32) -> u32 {
    const READ_WRITE: u32 = 3;
    let [result, address, ..] = svc::<0x01>([operation, address, 0, size, READ_WRITE]);
    check(result);
    address
}

fn connect_to_port(name: &core::ffi::CStr) -> u32 {
    let [result, session, ..] = svc::<0x2D>([0, name.as_ptr() as u32, 0, 0, 0]);
    check(result);
    session
}

fn request(session: u32, words: &[u32]) -> [u32; 5] {
    let storage: *mut u32;
    unsafe {
        asm!("mrc p15, 0, {}, c13, c0, 3", out(reg) storage);
        let buffer = storage.add(0x80 / 4);
        for (at, word) in words.iter().enumerate() {
            buffer.add(at).write_volatile(*word);
        }
        check(svc::<0x32>([session, 0, 0, 0, 0])[0]);
        check(buffer.add(1).read_volatile());
        core::array::from_fn(|at| buffer.add(at).read_volatile())
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    svc::<0x3C>([0; 5]);
    loop {}
}

#[unsafe(no_mangle)]
unsafe extern "C" fn memcpy(to: *mut c_void, from: *const c_void, size: usize) -> *mut c_void {
    for at in 0..size {
        to.cast::<u8>().add(at).write_volatile(from.cast::<u8>().add(at).read_volatile());
    }
    to
}
