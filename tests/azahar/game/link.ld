ENTRY(_start)

PHDRS
{
    text PT_LOAD FLAGS(5);
    rodata PT_LOAD FLAGS(4);
    data PT_LOAD FLAGS(6);
}

SECTIONS
{
    . = 0x00100000;
    .text : { KEEP(*(.text.fixed)) *(.text .text.*) } :text
    . = ALIGN(0x1000);
    .rodata : { *(.rodata .rodata.*) LONG(0) } :rodata
    . = ALIGN(0x1000);
    .data : { *(.data .data.*) LONG(0) } :data
    .bss (NOLOAD) : { *(.bss .bss.*) *(COMMON) } :data

    /DISCARD/ : { *(.ARM.*) *(.comment) *(.note .note.*) }
}
