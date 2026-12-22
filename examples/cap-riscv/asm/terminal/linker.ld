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
  .text : { *(.text.init) *(.text .text.*) *(.rodata .rodata.*) } > RAM
  .tohost : ALIGN(8) { *(.tohost) } > RAM
  .data : ALIGN(16) { *(.data .data.* .sdata .sdata.*) } > RAM
  .bss (NOLOAD) : ALIGN(16) { *(.bss .bss.* .sbss .sbss.*) } > RAM
  . = ALIGN(16);
  . += 4096;
  _stack_top = .;
}
