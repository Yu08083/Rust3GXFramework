use core::arch::naked_asm;
use core::ffi::c_void;

#[unsafe(naked)]
#[unsafe(no_mangle)]
unsafe extern "C" fn memcpy(destination: *mut c_void, source: *const c_void, size: usize) -> *mut c_void {
    naked_asm!(
        "push   {{r0, r4-r9, lr}}",
        "orr    r3, r0, r1",
        "tst    r3, #3",
        "bne    5f",
        "subs   r2, r2, #32",
        "blo    2f",
        "1:",
        "pld    [r1, #64]",
        "ldmia  r1!, {{r3-r9, r12}}",
        "stmia  r0!, {{r3-r9, r12}}",
        "subs   r2, r2, #32",
        "bhs    1b",
        "2:",
        "adds   r2, r2, #28",
        "blo    4f",
        "3:",
        "ldr    r3, [r1], #4",
        "str    r3, [r0], #4",
        "subs   r2, r2, #4",
        "bhs    3b",
        "4:",
        "add    r2, r2, #4",
        "5:",
        "subs   r2, r2, #1",
        "ldrbhs r3, [r1], #1",
        "strbhs r3, [r0], #1",
        "bhs    5b",
        "pop    {{r0, r4-r9, pc}}",
    )
}

#[unsafe(naked)]
#[unsafe(no_mangle)]
unsafe extern "C" fn memmove(destination: *mut c_void, source: *const c_void, size: usize) -> *mut c_void {
    naked_asm!(
        "sub    r3, r0, r1",
        "cmp    r3, r2",
        "bhs    {memcpy}",
        "push   {{r0, r4-r9, lr}}",
        "add    r0, r0, r2",
        "add    r1, r1, r2",
        "orr    r3, r0, r1",
        "tst    r3, #3",
        "bne    5f",
        "subs   r2, r2, #32",
        "blo    2f",
        "1:",
        "ldmdb  r1!, {{r3-r9, r12}}",
        "stmdb  r0!, {{r3-r9, r12}}",
        "subs   r2, r2, #32",
        "bhs    1b",
        "2:",
        "adds   r2, r2, #28",
        "blo    4f",
        "3:",
        "ldr    r3, [r1, #-4]!",
        "str    r3, [r0, #-4]!",
        "subs   r2, r2, #4",
        "bhs    3b",
        "4:",
        "add    r2, r2, #4",
        "5:",
        "subs   r2, r2, #1",
        "ldrbhs r3, [r1, #-1]!",
        "strbhs r3, [r0, #-1]!",
        "bhs    5b",
        "pop    {{r0, r4-r9, pc}}",
        memcpy = sym memcpy,
    )
}

#[unsafe(naked)]
#[unsafe(no_mangle)]
unsafe extern "C" fn memset(destination: *mut c_void, value: i32, size: usize) -> *mut c_void {
    naked_asm!(
        "and    r1, r1, #255",
        "orr    r1, r1, r1, lsl #8",
        "orr    r1, r1, r1, lsl #16",
        "mov    r12, r0",
        "1:",
        "tst    r12, #3",
        "beq    2f",
        "subs   r2, r2, #1",
        "strbhs r1, [r12], #1",
        "bhs    1b",
        "bx     lr",
        "2:",
        "push   {{r4, lr}}",
        "mov    r3, r1",
        "mov    r4, r1",
        "mov    lr, r1",
        "subs   r2, r2, #32",
        "blo    4f",
        "3:",
        "stmia  r12!, {{r1, r3, r4, lr}}",
        "stmia  r12!, {{r1, r3, r4, lr}}",
        "subs   r2, r2, #32",
        "bhs    3b",
        "4:",
        "adds   r2, r2, #28",
        "blo    6f",
        "5:",
        "str    r1, [r12], #4",
        "subs   r2, r2, #4",
        "bhs    5b",
        "6:",
        "add    r2, r2, #4",
        "7:",
        "subs   r2, r2, #1",
        "strbhs r1, [r12], #1",
        "bhs    7b",
        "pop    {{r4, pc}}",
    )
}

#[unsafe(naked)]
#[unsafe(no_mangle)]
unsafe extern "C" fn memcmp(left: *const c_void, right: *const c_void, size: usize) -> i32 {
    naked_asm!(
        "orr    r3, r0, r1",
        "tst    r3, #3",
        "bne    3f",
        "1:",
        "subs   r2, r2, #4",
        "blo    2f",
        "ldr    r3, [r0], #4",
        "ldr    r12, [r1], #4",
        "cmp    r3, r12",
        "beq    1b",
        "rev    r3, r3",
        "rev    r12, r12",
        "cmp    r3, r12",
        "movhi  r0, #1",
        "mvnlo  r0, #0",
        "bx     lr",
        "2:",
        "add    r2, r2, #4",
        "3:",
        "subs   r2, r2, #1",
        "movlo  r0, #0",
        "bxlo   lr",
        "ldrb   r3, [r0], #1",
        "ldrb   r12, [r1], #1",
        "subs   r3, r3, r12",
        "beq    3b",
        "mov    r0, r3",
        "bx     lr",
    )
}

#[unsafe(naked)]
#[unsafe(no_mangle)]
unsafe extern "C" fn bcmp(left: *const c_void, right: *const c_void, size: usize) -> i32 {
    naked_asm!("b {memcmp}", memcmp = sym memcmp)
}
