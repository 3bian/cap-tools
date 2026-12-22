/* Copyright 3bian Limited and Contributors. */
/* SPDX-License-Identifier: MIT */

OUTPUT_ARCH(riscv)
ENTRY(_start)

MEMORY
{
  RAM (rwx) : ORIGIN = 0x80000000, LENGTH = 128M
}

SECTIONS
{
  .text : {
    _text_start = .;
    *(.text.init) *(.text .text.*) *(.rodata .rodata.*)
    . = ALIGN(64);
    _text_end = .;
  } > RAM
  _data_start = .;
  .tohost : ALIGN(8) { *(.tohost) } > RAM
  .data : ALIGN(8) {
    *(.data .data.* .sdata .sdata.*)
    . = ALIGN(64);
    _data_end = .;
  } > RAM
  .bss (NOLOAD) : ALIGN(64) {
    _bss_start = .;
    *(.bss .bss.* .sbss .sbss.*)
    . = ALIGN(64);
    _bss_end = .;
  } > RAM
  .heap (NOLOAD) : ALIGN(64) {
    _heap_start = .;
    . += 8192;
    _heap_end = .;
  } > RAM
  .stacks (NOLOAD) : ALIGN(64) {
    _user_stack_bottom = .;
    . += 1024;
    _user_stack_top = .;
    _machine_stack_bottom = .;
    . += 1024;
    _machine_stack_top = .;
  } > RAM
}
