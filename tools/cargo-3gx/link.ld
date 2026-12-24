ENTRY(_start)

PHDRS
{
    code   PT_LOAD FLAGS(5);
    rodata PT_LOAD FLAGS(4);
    data   PT_LOAD FLAGS(6);
}

SECTIONS
{
    . = 0x07000100;

    .text : {
        KEEP(*(.text.r3f_start))
        *(.text .text.*)
        . = ALIGN(16);
    } :code

    .rodata : {
        *(.rodata .rodata.*)
        . = ALIGN(16);
    } :rodata

    .data : {
        *(.data .data.*)
        . = ALIGN(16);
    } :data

    .bss (NOLOAD) : {
        __bss_start__ = .;
        *(.bss .bss.*)
        *(COMMON)
        . = ALIGN(16);
        __bss_end__ = .;
    } :data

    .3gx.meta 0 (INFO) : { KEEP(*(.3gx.meta)) }

    /DISCARD/ : {
        *(.ARM.exidx .ARM.exidx.*)
        *(.ARM.extab .ARM.extab.*)
        *(.ARM.attributes)
        *(.comment)
        *(.note .note.*)
    }
}
