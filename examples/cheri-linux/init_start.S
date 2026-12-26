// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT
//
// Linux PCuABI purecap entry stub: initializes __cap_relocs from the
// kernel-provided AT_CHERI_EXEC_RW_CAP / AT_CHERI_EXEC_RX_CAP auxv entries
// before entering C code.

    .section .text.boot, "ax"
    .globl _start
    .type _start, @function
_start:
    // Save Linux PCuABI entry registers:
    // a0 = argc, ca1 = argv, ca2 = envp, ca3 = auxv
    mv      s0, a0
    ymv     s1, a1
    ymv     s2, a2
    ymv     s3, a3

    // Default rx_cap (t4) = PCC, rw_cap (t3) = PCC (fallback for non-PCuABI).
    auipc   t4, 0
    ymv     t3, t4

    // Scan auxv (ca3): pairs of 16-byte elf_stack_item_t (type at 0, val at 16).
    // AT_CHERI_EXEC_RW_CAP = 60, AT_CHERI_EXEC_RX_CAP = 61.
    beqz    a3, 2f
    ymv     t0, a3
1:
    ld      t1, 0(t0)
    beqz    t1, 2f
    li      t2, 60
    bne     t1, t2, 10f
    ly      t3, 16(t0)
    j       11f
10:
    li      t2, 61
    bne     t1, t2, 11f
    ly      t4, 16(t0)
11:
    yaddi   t0, t0, 32
    j       1b

2:
    // Walk __cap_relocs: 40-byte entries { location, base, offset, length, perms }.
    lla     t0, __start___cap_relocs
    lla     t1, __stop___cap_relocs
20:
    bgeu    t0, t1, 24f
    yaddrw  t2, t4, t0
    ld      a2, 8(t2)
    ld      a3, 16(t2)
    ld      a4, 24(t2)
    ld      a5, 32(t2)

    // Function capability (bit 63 set): derive from rx_cap, keep RX bounds.
    blt     a5, zero, 21f

    // Constant / read-only capability (bit 62 set): derive from rx_cap, clear EXEC.
    slli    t5, a5, 1
    blt     t5, zero, 22f

    // Writable data capability: derive from rw_cap.
    yaddrw  a2, t3, a2
    beqz    a4, 23f
    ybndsrw a2, a2, a4
    j       23f

21:
    yaddrw  a2, t4, a2
    j       23f

22:
    yaddrw  a2, t4, a2
    beqz    a4, 220f
    ybndsrw a2, a2, a4
220:
    li      t5, 0x20000
    ypermc  a2, a2, t5

23:
    yadd    a2, a2, a3
    ld      a3, 0(t2)
    yaddrw  t2, t3, a3
    sy      a2, 0(t2)
    addi    t0, t0, 40
    j       20b

24:
    mv      a0, s0
    ymv     a1, s1
    ymv     a2, s2
    ymv     a3, s3
    call    init_main

25:
    j       25b
    .size _start, . - _start
