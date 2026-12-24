use super::emulator::is_emulator;
use super::{Handle, Result, ResultCode};

type Registers = [u32; 6];

#[cfg(target_arch = "arm")]
#[inline(always)]
unsafe fn call<const N: u32>(input: Registers) -> Registers {
    let [mut r0, mut r1, mut r2, mut r3, mut r4, mut r5] = input;
    unsafe {
        core::arch::asm!(
            "svc #{number}",
            number = const N,
            inlateout("r0") r0,
            inlateout("r1") r1,
            inlateout("r2") r2,
            inlateout("r3") r3,
            inlateout("r4") r4,
            inlateout("r5") r5,
            lateout("r12") _,
            options(nostack),
        );
    }
    [r0, r1, r2, r3, r4, r5]
}

#[cfg(not(target_arch = "arm"))]
unsafe fn call<const N: u32>(_: Registers) -> Registers {
    unreachable!("svc 0x{N:02X} は 3DS 上でしか使えません")
}

fn split(value: i64) -> [u32; 2] {
    [value as u32, (value >> 32) as u32]
}

fn join(low: u32, high: u32) -> u64 {
    u64::from(high) << 32 | u64::from(low)
}

pub const DEFAULT_PROCESSOR: i32 = -2;

pub unsafe fn create_thread(
    entry: unsafe extern "C" fn(u32) -> !,
    argument: u32,
    stack_top: usize,
    priority: i32,
    processor: i32,
) -> Result<Handle> {
    let entry = entry as usize as u32;
    let input = [priority as u32, entry, argument, stack_top as u32, processor as u32, 0];
    let output = unsafe { call::<0x08>(input) };
    ResultCode::check(output[0]).map(|()| Handle(output[1]))
}

pub fn exit_thread() -> ! {
    unsafe { call::<0x09>([0; 6]) };
    unreachable!()
}

pub fn sleep_thread(nanoseconds: i64) {
    let [low, high] = split(nanoseconds);
    unsafe { call::<0x0A>([low, high, 0, 0, 0, 0]) };
}

pub fn create_event() -> Result<Handle> {
    const ONE_SHOT: u32 = 0;
    let output = unsafe { call::<0x17>([0, ONE_SHOT, 0, 0, 0, 0]) };
    ResultCode::check(output[0]).map(|()| Handle(output[1]))
}

pub fn signal_event(event: Handle) -> Result<()> {
    ResultCode::check(unsafe { call::<0x18>([event.0, 0, 0, 0, 0, 0]) }[0])
}

pub fn wait_synchronization(object: Handle, timeout_ns: i64) -> Result<()> {
    let [low, high] = split(timeout_ns);
    ResultCode::check(unsafe { call::<0x24>([object.0, 0, low, high, 0, 0]) }[0])
}

pub fn close_handle(handle: Handle) {
    unsafe { call::<0x23>([handle.0, 0, 0, 0, 0, 0]) };
}

pub fn create_address_arbiter() -> Result<Handle> {
    let output = unsafe { call::<0x21>([0; 6]) };
    ResultCode::check(output[0]).map(|()| Handle(output[1]))
}

pub fn arbiter_wake(arbiter: Handle, address: *const i32, count: i32) {
    const SIGNAL: u32 = 0;
    unsafe { call::<0x22>([arbiter.0, address as usize as u32, SIGNAL, count as u32, 0, 0]) };
}

pub fn arbiter_wait_while_less(arbiter: Handle, address: *const i32, value: i32) {
    const WAIT_IF_LESS_THAN: u32 = 1;
    let address = address as usize as u32;
    unsafe { call::<0x22>([arbiter.0, address, WAIT_IF_LESS_THAN, value as u32, 0, 0]) };
}

pub fn system_tick() -> u64 {
    let output = unsafe { call::<0x28>([0; 6]) };
    join(output[0], output[1])
}

#[derive(Clone, Copy)]
#[repr(u32)]
pub enum ProcessInfo {
    TitleId = 0x10001,
    CodeSize = 0x10002,
    ConstantSize = 0x10003,
    DataSize = 0x10004,
    CodeAddress = 0x10005,
    ConstantAddress = 0x10006,
    DataAddress = 0x10007,
}

pub fn process_info(kind: ProcessInfo) -> Result<u64> {
    let output = unsafe { call::<0x2B>([0, Handle::CURRENT_PROCESS.0, kind as u32, 0, 0, 0]) };
    ResultCode::check(output[0]).map(|()| join(output[1], output[2]))
}

#[derive(Clone, Copy, Debug)]
pub struct MemoryRegion {
    pub address: u32,
    pub size: u32,
    pub permissions: u32,
    pub state: u32,
}

pub fn query_memory(address: u32) -> Result<MemoryRegion> {
    let [code, address, size, permissions, state, _] = unsafe { call::<0x02>([0, 0, address, 0, 0, 0]) };
    ResultCode::check(code).map(|()| MemoryRegion { address, size, permissions, state })
}

pub fn map_shared_memory(memory: Handle, address: u32, permissions: u32) -> Result<()> {
    const DO_NOT_CARE: u32 = 1 << 28;
    ResultCode::check(unsafe { call::<0x1F>([memory.0, address, permissions, DO_NOT_CARE, 0, 0]) }[0])
}

pub fn system_info(kind: u32) -> Result<u64> {
    let output = unsafe { call::<0x2A>([0, kind, 0, 0, 0, 0]) };
    ResultCode::check(output[0]).map(|()| join(output[1], output[2]))
}

pub fn physical_address(address: u32) -> u32 {
    let output = unsafe { call::<0x90>([address, 0, 0, 0, 0, 0]) };
    output[0]
}

pub fn flush_data_cache(address: u32, size: u32) {
    if !is_emulator() {
        unsafe { call::<0x91>([address, size, 0, 0, 0, 0]) };
    }
}

pub fn invalidate_instruction_cache(address: u32, size: u32) {
    unsafe { call::<0x93>([address, size, 0, 0, 0, 0]) };
}

pub fn make_memory_writable() -> Result<()> {
    const MAKE_WRITABLE: u32 = 1;
    let input = [Handle::CURRENT_PROCESS.0, MAKE_WRITABLE, 0, 0, 0, 0];
    ResultCode::check(unsafe { call::<0xB3>(input) }[0])
}

pub fn schedule_threads_without(lock: bool, mark: u32) -> Result<()> {
    const SCHEDULE_THREADS: u32 = 6;
    let input = [Handle::CURRENT_PROCESS.0, SCHEDULE_THREADS, lock as u32, mark, 0, 0];
    ResultCode::check(unsafe { call::<0xB3>(input) }[0])
}

pub unsafe fn schedule_threads(lock: bool, selects: unsafe extern "C" fn(*const u32) -> bool) -> Result<()> {
    const SCHEDULE_THREADS: u32 = 5;
    let selects = selects as usize as u32;
    let input = [Handle::CURRENT_PROCESS.0, SCHEDULE_THREADS, lock as u32, selects, 0, 0];
    ResultCode::check(unsafe { call::<0xB3>(input) }[0])
}

fn set_kernel_state(kind: u32, parameters: [u32; 3]) -> Result<()> {
    let [first, second, third] = parameters;
    ResultCode::check(unsafe { call::<0x7C>([kind, first, second, third, 0, 0]) }[0])
}

pub fn enable_watchpoints() -> Result<()> {
    set_kernel_state(0x10003, [0; 3])
}

pub fn set_watchpoint(index: usize, address: u32, control: u32) -> Result<()> {
    const CONTEXT_ID: u32 = 0x10000;
    let output = unsafe { call::<0x29>([0, Handle::CURRENT_PROCESS.0, CONTEXT_ID, 0, 0, 0]) };
    ResultCode::check(output[0])?;
    set_kernel_state(0x10005 + index as u32, [address, control, output[1]])
}

pub fn clear_watchpoint(index: usize) {
    if !is_emulator() {
        let _ = set_kernel_state(0x10004, [index as u32, 0, 0]);
    }
}

pub fn connect_to_port(name: &core::ffi::CStr) -> Result<Handle> {
    let output = unsafe { call::<0x2D>([0, name.as_ptr() as usize as u32, 0, 0, 0, 0]) };
    ResultCode::check(output[0]).map(|()| Handle(output[1]))
}

pub unsafe fn send_sync_request(session: Handle) -> Result<()> {
    ResultCode::check(unsafe { call::<0x32>([session.0, 0, 0, 0, 0, 0]) }[0])
}

pub fn break_process() -> ! {
    const PANIC: u32 = 0;
    unsafe { call::<0x3C>([PANIC, 0, 0, 0, 0, 0]) };
    exit_thread()
}

pub fn output_debug_string(text: &str) {
    unsafe { call::<0x3D>([text.as_ptr() as usize as u32, text.len() as u32, 0, 0, 0, 0]) };
}

#[cfg(target_arch = "arm")]
pub fn thread_local_storage() -> *mut u32 {
    let address: *mut u32;
    unsafe {
        core::arch::asm!(
            "mrc p15, 0, {}, c13, c0, 3",
            out(reg) address,
            options(nomem, nostack, preserves_flags),
        );
    }
    address
}

#[cfg(not(target_arch = "arm"))]
pub fn thread_local_storage() -> *mut u32 {
    unreachable!("TLS は 3DS 上でしか使えません")
}
