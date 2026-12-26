// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

    .section .text.boot, "ax"
    .globl _start
_start:
    mv      s0, a0
    mv      s1, a1

    lla     sp, boot_stack_top

    lla     t0, __bss_start
    lla     t1, __bss_end
1:
    bgeu    t0, t1, 2f
    sd      zero, 0(t0)
    addi    t0, t0, 8
    j       1b
2:
    mv      a0, s0
    mv      a1, s1
    call    freebsd_kmain

5:
    wfi
    j       5b

    .section .bss
    .align 16
boot_stack:
    .space 32768
boot_stack_top:
