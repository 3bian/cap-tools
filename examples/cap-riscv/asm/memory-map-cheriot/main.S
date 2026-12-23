// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

  .section .text.init, "ax"
  .globl _start
_start:
  cspecialr cgp, mtdc
  lui t0, %hi(_machine_stack_top)
  addi t0, t0, %lo(_machine_stack_top)
  csetaddr csp, cgp, t0
  auipcc ct0, 0
  lui t1, %hi(trap)
  addi t1, t1, %lo(trap)
  csetaddr ct0, ct0, t1
  cspecialw mtcc, ct0
  li t0, 0x02004000
  csetaddr ct0, cgp, t0
  li t1, -1
  sw t1, 0(t0)
  sw t1, 4(t0)
  li t0, 128
  csrs mie, t0

  lui a0, %hi(banner)
  addi a0, a0, %lo(banner)
  cjal cra, print
  cjal cra, report_regions

  lui t0, %hi(state_prng)
  addi t0, t0, %lo(state_prng)
  csetaddr ct0, cgp, t0
  lui t1, %hi(2463534242)
  addi t1, t1, %lo(2463534242)
  sw t1, 0(t0)

  lui a0, %hi(text_run)
  addi a0, a0, %lo(text_run)
  cjal cra, print

step:
  lui t0, %hi(state_step)
  addi t0, t0, %lo(state_step)
  csetaddr ct0, cgp, t0
  lw s0, 0(t0)
  addi s0, s0, 1
  sw s0, 0(t0)

  cjal cra, random
  mv s1, a0
  li t0, 7
  remu t0, s0, t0
  beqz t0, break_a_rule
  andi t0, s1, 3
  li t1, 3
  beq t0, t1, free_one

allocate_one:
  cjal cra, empty_slot
  beqz a0, free_one
  mv a4, a0
  srli t0, s1, 8
  li t1, 5
  remu t0, t0, t1
  addi t0, t0, 1
  slli a5, t0, 6
  mv a0, a5
  cjal cra, do_alloc
  beqz a0, free_one
  csetaddr ct0, cgp, a4
  sc ca0, 0(ct0)
  cgetaddr t1, ca0
  sw t1, 8(t0)
  sw a5, 12(t0)
  li t0, 0
1:
  cincaddr ct1, ca0, t0
  sw s0, 0(t1)
  addi t0, t0, 4
  blt t0, a5, 1b
  cjal cnull, pause

free_one:
  srli t0, s1, 16
  li t1, 6
  remu t0, t0, t1
  li t2, 6
2:
  slli t1, t0, 4
  lui a0, %hi(slots)
  addi a0, a0, %lo(slots)
  add a0, a0, t1
  csetaddr ct1, cgp, a0
  lw a1, 8(t1)
  bnez a1, 3f
  addi t0, t0, 1
  li a2, 6
  bne t0, a2, 4f
  li t0, 0
4:
  addi t2, t2, -1
  bnez t2, 2b
  cjal cnull, pause
3:
  lw a2, 12(t1)
  sc cnull, 0(ct1)
  sw zero, 8(t1)
  sw zero, 12(t1)
  mv a0, a1
  mv a1, a2
  cjal cra, do_free
  cjal cnull, pause

break_a_rule:
  cjal cra, first_live_slot
  beqz a0, allocate_one
  csetaddr ct0, cgp, a0
  lc ca0, 0(ct0)
  lw a1, 12(t0)

  lui t0, %hi(state_viol)
  addi t0, t0, %lo(state_viol)
  csetaddr ct1, cgp, t0
  lw t2, 0(t1)
  li t0, 3
  remu t0, t2, t0
  addi t2, t2, 1
  sw t2, 0(t1)

  beqz t0, viol_bounds
  li t1, 1
  beq t0, t1, viol_tag

viol_perm:
  li t0, 0x20
  candperm ca0, ca0, t0
  sw s0, 0(a0)
  cjal cnull, pause

viol_bounds:
  cincaddr ca0, ca0, a1
  sw s0, 0(a0)
  cjal cnull, pause

viol_tag:
  ccleartag ca0, ca0
  sw s0, 0(a0)
  cjal cnull, pause

pause:
  li a0, 500000
  cjal cra, delay
  cjal cnull, step

  .align 2
trap:
  cincaddrimm csp, csp, -96
  sc cra, 0(csp)
  sc ct0, 8(csp)
  sc ct1, 16(csp)
  sc ct2, 24(csp)
  sc cs0, 32(csp)
  sc cs1, 40(csp)
  sc ca0, 48(csp)
  sc ca1, 56(csp)
  sc ca2, 64(csp)
  sc ca3, 72(csp)
  sc ca4, 80(csp)
  sc ca5, 88(csp)

  cgetaddr a0, ca0
  csrr a1, mcause
  cspecialr ct0, mepcc
  cgetaddr a2, ct0
  cjal cra, report_violation

  cspecialr ct0, mepcc
  lhu t1, 0(t0)
  andi t1, t1, 3
  li t2, 3
  cincaddrimm ct0, ct0, 2
  bne t1, t2, 1f
  cincaddrimm ct0, ct0, 2
1:
  cspecialw mepcc, ct0

  lc cra, 0(csp)
  lc ct0, 8(csp)
  lc ct1, 16(csp)
  lc ct2, 24(csp)
  lc cs0, 32(csp)
  lc cs1, 40(csp)
  lc ca0, 48(csp)
  lc ca1, 56(csp)
  lc ca2, 64(csp)
  lc ca3, 72(csp)
  lc ca4, 80(csp)
  lc ca5, 88(csp)
  cincaddrimm csp, csp, 96
  mret

do_alloc:
  cincaddrimm csp, csp, -32
  sc cra, 0(csp)
  sw a0, 8(sp)
  beqz a0, alloc_fail
  addi t1, a0, 63
  srli t1, t1, 6
  lui t0, %hi(unit_map)
  addi t0, t0, %lo(unit_map)
  csetaddr ct2, cgp, t0
  li a2, 0
  li a3, 0
1:
  li t0, 128
  bge a2, t0, alloc_fail
  cincaddr ct0, ct2, a2
  lbu t0, 0(t0)
  addi a2, a2, 1
  bnez t0, 2f
  addi a3, a3, 1
  beq a3, t1, 3f
  cjal cnull, 1b
2:
  li a3, 0
  cjal cnull, 1b
3:
  sub a2, a2, t1
  mv a3, t1
  mv t1, a2
4:
  cincaddr ct0, ct2, t1
  li a1, 1
  sb a1, 0(t0)
  addi t1, t1, 1
  addi a3, a3, -1
  bnez a3, 4b

  lui t0, %hi(_heap_start)
  addi t0, t0, %lo(_heap_start)
  slli a2, a2, 6
  add a0, t0, a2
  lw a1, 8(sp)
  csetaddr ca2, cgp, a0
  csetbounds ca2, ca2, a1
  sc ca2, 16(csp)
  cjal cra, report_alloc
  lc ca0, 16(csp)
  lc cra, 0(csp)
  cincaddrimm csp, csp, 32
  cjalr cnull, cra, 0
alloc_fail:
  cmove ca0, cnull
  lc cra, 0(csp)
  cincaddrimm csp, csp, 32
  cjalr cnull, cra, 0

do_free:
  cincaddrimm csp, csp, -32
  sc cra, 0(csp)
  sw a0, 8(sp)
  beqz a0, 2f
  addi a2, a1, 63
  srli a2, a2, 6
  lui t0, %hi(_heap_start)
  addi t0, t0, %lo(_heap_start)
  sub t1, a0, t0
  srli t1, t1, 6
  lui t0, %hi(unit_map)
  addi t0, t0, %lo(unit_map)
  csetaddr ct2, cgp, t0
1:
  beqz a2, 2f
  li t0, 128
  bge t1, t0, 2f
  cincaddr ct0, ct2, t1
  sb zero, 0(t0)
  addi t1, t1, 1
  addi a2, a2, -1
  cjal cnull, 1b
2:
  lw a0, 8(sp)
  cjal cra, report_free
  lc cra, 0(csp)
  cincaddrimm csp, csp, 32
  cjalr cnull, cra, 0

empty_slot:
  li t0, 0
1:
  slli t1, t0, 4
  lui a0, %hi(slots)
  addi a0, a0, %lo(slots)
  add a0, a0, t1
  csetaddr ct2, cgp, a0
  lw t2, 8(t2)
  beqz t2, 2f
  addi t0, t0, 1
  li t1, 6
  blt t0, t1, 1b
  li a0, 0
2:
  cjalr cnull, cra, 0

first_live_slot:
  li t0, 0
1:
  slli t1, t0, 4
  lui a0, %hi(slots)
  addi a0, a0, %lo(slots)
  add a0, a0, t1
  csetaddr ct2, cgp, a0
  lw t2, 8(t2)
  bnez t2, 2f
  addi t0, t0, 1
  li t1, 6
  blt t0, t1, 1b
  li a0, 0
2:
  cjalr cnull, cra, 0

delay:
  li t0, 0x0200bff8
  csetaddr ct0, cgp, t0
1:
  lw t2, 4(t0)
  lw t1, 0(t0)
  lw a1, 4(t0)
  bne t2, a1, 1b
  add t1, t1, a0
  sltu a2, t1, a0
  add t2, t2, a2
  li t0, 0x02004000
  csetaddr ct0, cgp, t0
  li a2, -1
  sw a2, 4(t0)
  sw t1, 0(t0)
  sw t2, 4(t0)
2:
  wfi
  csrr t1, mip
  andi t1, t1, 128
  beqz t1, 2b
  sw a2, 0(t0)
  sw a2, 4(t0)
  cjalr cnull, cra, 0

random:
  lui t0, %hi(state_prng)
  addi t0, t0, %lo(state_prng)
  csetaddr ct0, cgp, t0
  lw a0, 0(t0)
  slli t1, a0, 13
  xor a0, a0, t1
  srli t1, a0, 17
  xor a0, a0, t1
  slli t1, a0, 5
  xor a0, a0, t1
  sw a0, 0(t0)
  cjalr cnull, cra, 0

.macro REGION start, end, flags, name
  lui a0, %hi(\start)
  addi a0, a0, %lo(\start)
  lui a1, %hi(\end)
  addi a1, a1, %lo(\end)
  li a2, \flags
  lui a3, %hi(\name)
  addi a3, a3, %lo(\name)
  cjal cra, report_region
.endm

report_regions:
  cincaddrimm csp, csp, -16
  sc cra, 0(csp)
  li a0, 'B'
  cjal cra, meta_byte
  REGION _text_start, _text_end, 5, name_text
  REGION _data_start, _data_end, 0, name_data
  REGION _bss_start, _bss_end, 0, name_bss
  REGION _heap_start, _heap_end, 8, name_heap
  REGION _machine_stack_bottom, _machine_stack_top, 0, name_machine_stack
  lc cra, 0(csp)
  cincaddrimm csp, csp, 16
  cjalr cnull, cra, 0

report_region:
  cincaddrimm csp, csp, -40
  sc cra, 0(csp)
  sw a0, 8(sp)
  sw a1, 12(sp)
  sw a2, 16(sp)
  sw a3, 20(sp)
  li a0, 'R'
  cjal cra, meta_byte
  lw a0, 8(sp)
  cjal cra, meta_word
  lw a0, 12(sp)
  lw t0, 8(sp)
  sub a0, a0, t0
  cjal cra, meta_word
  lw a0, 16(sp)
  cjal cra, meta_byte
  lw a0, 20(sp)
  cjal cra, length
  sw a0, 24(sp)
  cjal cra, meta_byte
  lw t0, 20(sp)
  sw t0, 28(sp)
  lw t0, 24(sp)
  sw t0, 32(sp)
1:
  lw t2, 32(sp)
  beqz t2, 2f
  lw t1, 28(sp)
  csetaddr ct0, cgp, t1
  lbu a0, 0(t0)
  addi t1, t1, 1
  sw t1, 28(sp)
  addi t2, t2, -1
  sw t2, 32(sp)
  cjal cra, meta_byte
  cjal cnull, 1b
2:
  lui a0, %hi(text_region)
  addi a0, a0, %lo(text_region)
  cjal cra, print
  lw a0, 20(sp)
  cjal cra, print
  li a0, ' '
  cjal cra, putc
  lw a0, 8(sp)
  cjal cra, print_hex
  li a0, ' '
  cjal cra, putc
  lw a0, 12(sp)
  cjal cra, print_hex
  lui a0, %hi(text_eol)
  addi a0, a0, %lo(text_eol)
  cjal cra, print
  lc cra, 0(csp)
  cincaddrimm csp, csp, 40
  cjalr cnull, cra, 0

report_alloc:
  cincaddrimm csp, csp, -32
  sc cra, 0(csp)
  sw a0, 8(sp)
  sw a1, 12(sp)
  li a0, 'A'
  cjal cra, meta_byte
  lw a0, 8(sp)
  cjal cra, meta_word
  lw a0, 12(sp)
  cjal cra, meta_word
  lui a0, %hi(text_alloc)
  addi a0, a0, %lo(text_alloc)
  cjal cra, print
  lw a0, 8(sp)
  cjal cra, print_hex
  li a0, ' '
  cjal cra, putc
  lw a0, 12(sp)
  cjal cra, print_hex
  lui a0, %hi(text_eol)
  addi a0, a0, %lo(text_eol)
  cjal cra, print
  lc cra, 0(csp)
  cincaddrimm csp, csp, 32
  cjalr cnull, cra, 0

report_free:
  cincaddrimm csp, csp, -16
  sc cra, 0(csp)
  sw a0, 8(sp)
  li a0, 'F'
  cjal cra, meta_byte
  lw a0, 8(sp)
  cjal cra, meta_word
  lui a0, %hi(text_free)
  addi a0, a0, %lo(text_free)
  cjal cra, print
  lw a0, 8(sp)
  cjal cra, print_hex
  lui a0, %hi(text_eol)
  addi a0, a0, %lo(text_eol)
  cjal cra, print
  lc cra, 0(csp)
  cincaddrimm csp, csp, 16
  cjalr cnull, cra, 0

report_violation:
  cincaddrimm csp, csp, -32
  sc cra, 0(csp)
  sw a0, 8(sp)
  sw a1, 12(sp)
  sw a2, 16(sp)
  li a0, 'V'
  cjal cra, meta_byte
  lw a0, 8(sp)
  cjal cra, meta_word
  lw a0, 12(sp)
  cjal cra, meta_word
  lw a0, 16(sp)
  cjal cra, meta_word
  lui a0, %hi(text_violation)
  addi a0, a0, %lo(text_violation)
  cjal cra, print
  lw a0, 8(sp)
  cjal cra, print_hex
  lui a0, %hi(text_cause)
  addi a0, a0, %lo(text_cause)
  cjal cra, print
  lw a0, 12(sp)
  cjal cra, print_hex
  lui a0, %hi(text_pc)
  addi a0, a0, %lo(text_pc)
  cjal cra, print
  lw a0, 16(sp)
  cjal cra, print_hex
  lui a0, %hi(text_eol)
  addi a0, a0, %lo(text_eol)
  cjal cra, print
  lc cra, 0(csp)
  cincaddrimm csp, csp, 32
  cjalr cnull, cra, 0

meta_word:
  cincaddrimm csp, csp, -24
  sc cra, 0(csp)
  sw a0, 8(sp)
  li t0, 4
  sw t0, 12(sp)
1:
  lw a0, 8(sp)
  andi a0, a0, 0xff
  cjal cra, meta_byte
  lw t0, 8(sp)
  srli t0, t0, 8
  sw t0, 8(sp)
  lw t0, 12(sp)
  addi t0, t0, -1
  sw t0, 12(sp)
  bnez t0, 1b
  lc cra, 0(csp)
  cincaddrimm csp, csp, 24
  cjalr cnull, cra, 0

meta_byte:
  li t0, 0x10001000
  csetaddr ct0, cgp, t0
1:
  lbu t1, 20(t0)
  andi t1, t1, 0x20
  beqz t1, 1b
  sb a0, 0(t0)
  cjalr cnull, cra, 0

length:
  mv t0, a0
1:
  csetaddr ct1, cgp, t0
  lbu t1, 0(t1)
  beqz t1, 2f
  addi t0, t0, 1
  cjal cnull, 1b
2:
  sub a0, t0, a0
  cjalr cnull, cra, 0

putc:
  li t0, 0x10000000
  csetaddr ct0, cgp, t0
1:
  lbu t1, 20(t0)
  andi t1, t1, 0x20
  beqz t1, 1b
  sb a0, 0(t0)
  cjalr cnull, cra, 0

print:
  cincaddrimm csp, csp, -16
  sc cra, 0(csp)
  sw a0, 8(sp)
1:
  lw t0, 8(sp)
  csetaddr ct1, cgp, t0
  lbu a0, 0(t1)
  beqz a0, 2f
  addi t0, t0, 1
  sw t0, 8(sp)
  cjal cra, putc
  cjal cnull, 1b
2:
  lc cra, 0(csp)
  cincaddrimm csp, csp, 16
  cjalr cnull, cra, 0

print_hex:
  cincaddrimm csp, csp, -24
  sc cra, 0(csp)
  sw a0, 8(sp)
  li a0, '0'
  cjal cra, putc
  li a0, 'x'
  cjal cra, putc
  li t0, 8
  sw t0, 12(sp)
1:
  lw t0, 8(sp)
  srli a0, t0, 28
  slli t0, t0, 4
  sw t0, 8(sp)
  li t1, 10
  blt a0, t1, 2f
  addi a0, a0, 'a' - '0' - 10
2:
  addi a0, a0, '0'
  cjal cra, putc
  lw t0, 12(sp)
  addi t0, t0, -1
  sw t0, 12(sp)
  bnez t0, 1b
  lc cra, 0(csp)
  cincaddrimm csp, csp, 24
  cjalr cnull, cra, 0

  .section .rodata
banner:
  .asciz "cap-riscv CHERIoT memory-map example: the map goes out on uart1 at 0x10001000\r\n"
text_run:
  .asciz "CHERIoT: allocating bounded capabilities, freeing, and triggering hardware capability faults\r\n"
text_region:
  .asciz "region "
text_alloc:
  .asciz "alloc "
text_free:
  .asciz "free "
text_violation:
  .asciz "violation at "
text_cause:
  .asciz " cause "
text_pc:
  .asciz " pc "
text_eol:
  .asciz "\r\n"
name_text:
  .asciz "code"
name_data:
  .asciz "data"
name_bss:
  .asciz "bss"
name_heap:
  .asciz "heap"
name_machine_stack:
  .asciz "machine stack"

  .section .tohost, "aw", @progbits
  .align 3
  .globl tohost
tohost:
  .dword 0
  .globl fromhost
fromhost:
  .dword 0

  .section .data
  .align 3
state_prng:
  .word 0
state_step:
  .word 0
state_viol:
  .word 0
  .align 3
slots:
  .skip 96

  .section .bss
unit_map:
  .skip 128

  .section .heap, "aw", @nobits
  .skip 8192

  .section .stacks, "aw", @nobits
  .skip 2048
