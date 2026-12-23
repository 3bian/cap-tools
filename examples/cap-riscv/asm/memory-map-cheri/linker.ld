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
  . = 0x80000000;
  .text : {
    _text_start = .;
    *(.text.init) *(.text .text.*) *(.rodata .rodata.*)
    . = ALIGN(64);
    _text_end = .;
  } > RAM
  _data_start = .;
  .tohost : {
    . = ALIGN(8);
    *(.tohost)
  } > RAM
  .data : {
    . = ALIGN(16);
    *(.data .data.* .sdata .sdata.*)
    . = ALIGN(64);
    _data_end = .;
  } > RAM
  .bss : {
    . = ALIGN(64);
    _bss_start = .;
    *(.bss .bss.* .sbss .sbss.*)
    . = ALIGN(64);
    _bss_end = .;
  } > RAM
  .heap : {
    . = ALIGN(64);
    _heap_start = .;
    *(.heap)
    . = ALIGN(64);
    _heap_end = .;
  } > RAM
  .stacks : {
    . = ALIGN(64);
    _machine_stack_bottom = .;
    *(.stacks)
    . = ALIGN(64);
    _machine_stack_top = .;
  } > RAM
}
