use core::arch::naked_asm;

#[unsafe(naked)]
#[unsafe(no_mangle)]
#[unsafe(link_section = ".text.r3f_start")]
unsafe extern "C" fn _start() {
    naked_asm!(
        "push  {{r4, lr}}",
        "mov   r4, sp",
        "bic   sp, sp, #7",
        "ldr   r0, =__bss_start__",
        "ldr   r1, =__bss_end__",
        "mov   r2, #0",
        "1:",
        "cmp   r0, r1",
        "strlo r2, [r0], #4",
        "blo   1b",
        "bl    {boot}",
        "mov   sp, r4",
        "pop   {{r4, pc}}",
        ".ltorg",
        boot = sym super::boot,
    )
}

#[unsafe(naked)]
pub unsafe extern "C" fn thread_entry(ready: u32) -> ! {
    naked_asm!(
        "mov   r1, #0x03000000",
        "vmsr  fpscr, r1",
        "b     {plugin_thread}",
        plugin_thread = sym super::plugin_thread,
    )
}
