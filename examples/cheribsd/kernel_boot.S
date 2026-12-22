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
    yaddi   t0, t0, 8
    j       1b
2:
    auipc   t3, 0
    lla     t0, __start___cap_relocs
    lla     t1, __stop___cap_relocs
20:
    bgeu    t0, t1, 23f
    yaddrw  t2, t3, t0
    ld      a2, 8(t2)
    ld      a3, 16(t2)
    ld      a4, 24(t2)
    ld      a5, 32(t2)
    yaddrw  a2, t3, a2
    beqz    a4, 21f
    ybndsrw a2, a2, a4
21:
    yadd    a2, a2, a3
    slli    a5, a5, 1
    bge     a5, zero, 22f
    li      a5, 1
    ypermc  a2, a2, a5
22:
    ld      a3, 0(t2)
    yaddrw  t2, t3, a3
    sy      a2, 0(t2)
    addi    t0, t0, 40
    j       20b
23:
    mv      a0, s0
    beqz    s1, 3f
    auipc   t2, 0
    yaddrw  a1, t2, s1
    j       4f
3:
    mv      a1, zero
4:
    call    cheribsd_kmain

5:
    wfi
    j       5b

    .section .bss
    .align 16
boot_stack:
    .space 32768
boot_stack_top:
