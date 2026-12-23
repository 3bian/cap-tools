// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

  .section .text.init, "ax"
  .globl _start
_start:
  auipc gp, 0
  lla sp, _machine_stack_top
  lla t0, trap
  csrw mtvec, t0
  li t0, 0x02004000
  yaddrw t0, gp, t0
  li t1, -1
  sd t1, 0(t0)
  li t0, 128
  csrs mie, t0

  lla a0, banner
  call print
  call report_regions

  lla t0, state_prng
  li t1, 2463534242
  sw t1, 0(t0)

  lla a0, text_run
  call print

step:
  lla t0, state_step
  lw s0, 0(t0)
  addi s0, s0, 1
  sw s0, 0(t0)

  call random
  mv s1, a0
  li t0, 7
  remuw t0, s0, t0
  beqz t0, break_a_rule
  andi t0, s1, 3
  li t1, 3
  beq t0, t1, free_one

allocate_one:
  call empty_slot
  beqz a0, free_one
  ymv s2, a0
  srliw t0, s1, 8
  li t1, 5
  remuw t0, t0, t1
  addi t0, t0, 1
  slli s3, t0, 6
  mv a0, s3
  call do_alloc
  beqz a0, free_one
  sy a0, 0(s2)
  sd a0, 16(s2)
  sd s3, 24(s2)
  li t0, 0
1:
  yadd t1, a0, t0
  sw s0, 0(t1)
  addi t0, t0, 4
  blt t0, s3, 1b
  j pause

free_one:
  srliw t0, s1, 16
  li t1, 6
  remuw t0, t0, t1
  li t2, 6
2:
  slli t1, t0, 5
  lla a0, slots
  yadd t3, a0, t1
  ld a1, 16(t3)
  bnez a1, 3f
  addi t0, t0, 1
  li a2, 6
  bne t0, a2, 4f
  li t0, 0
4:
  addi t2, t2, -1
  bnez t2, 2b
  j pause
3:
  ld a2, 24(t3)
  sy zero, 0(t3)
  sd zero, 16(t3)
  sd zero, 24(t3)
  mv a0, a1
  mv a1, a2
  call do_free
  j pause

break_a_rule:
  call first_live_slot
  beqz a0, allocate_one
  ymv t3, a0
  ly a0, 0(t3)
  ld a1, 24(t3)

  lla t1, state_viol
  lw t2, 0(t1)
  li t0, 3
  remuw t0, t2, t0
  addi t2, t2, 1
  sw t2, 0(t1)

  beqz t0, viol_bounds
  li t1, 1
  beq t0, t1, viol_tag

viol_perm:
  li t0, 1
  ypermc a0, a0, t0
  sw s0, 0(a0)
  j pause

viol_bounds:
  yadd a0, a0, a1
  sw s0, 0(a0)
  j pause

viol_tag:
  yaddrw a0, zero, a0
  sw s0, 0(a0)
  j pause

pause:
  li a0, 500000
  call delay
  j step

  .align 2
trap:
  yaddi sp, sp, -256
  sy ra, 0(sp)
  sy t0, 16(sp)
  sy t1, 32(sp)
  sy t2, 48(sp)
  sy t3, 64(sp)
  sy t4, 80(sp)
  sy t5, 96(sp)
  sy t6, 112(sp)
  sy a0, 128(sp)
  sy a1, 144(sp)
  sy a2, 160(sp)
  sy a3, 176(sp)
  sy a4, 192(sp)
  sy a5, 208(sp)
  sy s0, 224(sp)
  sy s1, 240(sp)

  csrr a0, mtval
  csrr a1, mcause
  csrr a2, mepc
  call report_violation

  csrr t0, mepc
  yaddrw t1, gp, t0
  lhu t2, 0(t1)
  andi t2, t2, 3
  li t3, 3
  addi t0, t0, 2
  bne t2, t3, 1f
  addi t0, t0, 2
1:
  yaddrw t0, gp, t0
  csrw mepc, t0

  ly ra, 0(sp)
  ly t0, 16(sp)
  ly t1, 32(sp)
  ly t2, 48(sp)
  ly t3, 64(sp)
  ly t4, 80(sp)
  ly t5, 96(sp)
  ly t6, 112(sp)
  ly a0, 128(sp)
  ly a1, 144(sp)
  ly a2, 160(sp)
  ly a3, 176(sp)
  ly a4, 192(sp)
  ly a5, 208(sp)
  ly s0, 224(sp)
  ly s1, 240(sp)
  yaddi sp, sp, 256
  mret

do_alloc:
  yaddi sp, sp, -48
  sy ra, 0(sp)
  sd a0, 16(sp)
  beqz a0, alloc_fail
  addi t1, a0, 63
  srli t1, t1, 6
  lla t2, unit_map
  li a2, 0
  li a3, 0
1:
  li t0, 128
  bge a2, t0, alloc_fail
  yadd t0, t2, a2
  lbu t3, 0(t0)
  addi a2, a2, 1
  bnez t3, 2f
  addi a3, a3, 1
  beq a3, t1, 3f
  j 1b
2:
  li a3, 0
  j 1b
3:
  sub a2, a2, t1
  mv a3, t1
  mv t1, a2
4:
  yadd t0, t2, t1
  li a1, 1
  sb a1, 0(t0)
  addi t1, t1, 1
  addi a3, a3, -1
  bnez a3, 4b

  lla t0, _heap_start
  slli a2, a2, 6
  add a0, t0, a2
  ld a1, 16(sp)
  yaddrw a2, gp, a0
  ybndsw a2, a2, a1
  sy a2, 32(sp)
  call report_alloc
  ly a0, 32(sp)
  ly ra, 0(sp)
  yaddi sp, sp, 48
  ret
alloc_fail:
  ymv a0, zero
  ly ra, 0(sp)
  yaddi sp, sp, 48
  ret

do_free:
  yaddi sp, sp, -32
  sy ra, 0(sp)
  sd a0, 16(sp)
  beqz a0, 2f
  addi a2, a1, 63
  srli a2, a2, 6
  lla t0, _heap_start
  sub t1, a0, t0
  srli t1, t1, 6
  lla t2, unit_map
1:
  beqz a2, 2f
  li t0, 128
  bge t1, t0, 2f
  yadd t0, t2, t1
  sb zero, 0(t0)
  addi t1, t1, 1
  addi a2, a2, -1
  j 1b
2:
  ld a0, 16(sp)
  call report_free
  ly ra, 0(sp)
  yaddi sp, sp, 32
  ret

empty_slot:
  li t0, 0
1:
  slli t1, t0, 5
  lla a0, slots
  yadd a0, a0, t1
  ld t2, 16(a0)
  beqz t2, 2f
  addi t0, t0, 1
  li t1, 6
  blt t0, t1, 1b
  ymv a0, zero
2:
  ret

first_live_slot:
  li t0, 0
1:
  slli t1, t0, 5
  lla a0, slots
  yadd a0, a0, t1
  ld t2, 16(a0)
  bnez t2, 2f
  addi t0, t0, 1
  li t1, 6
  blt t0, t1, 1b
  ymv a0, zero
2:
  ret

delay:
  li t0, 0x0200bff8
  yaddrw t0, gp, t0
  ld t1, 0(t0)
  add t1, t1, a0
  li t0, 0x02004000
  yaddrw t0, gp, t0
  sd t1, 0(t0)
1:
  wfi
  csrr t2, mip
  andi t2, t2, 128
  beqz t2, 1b
  li t2, -1
  sd t2, 0(t0)
  ret

random:
  lla t0, state_prng
  lwu a0, 0(t0)
  slliw t1, a0, 13
  xor a0, a0, t1
  srliw t1, a0, 17
  xor a0, a0, t1
  slliw t1, a0, 5
  xor a0, a0, t1
  sw a0, 0(t0)
  ret

.macro REGION start, end, flags, name
  lla a0, \start
  lla a1, \end
  li a2, \flags
  lla a3, \name
  call report_region
.endm

report_regions:
  yaddi sp, sp, -16
  sy ra, 0(sp)
  li a0, 'B'
  call meta_byte
  REGION _text_start, _text_end, 5, name_text
  REGION _data_start, _data_end, 0, name_data
  REGION _bss_start, _bss_end, 0, name_bss
  REGION _heap_start, _heap_end, 8, name_heap
  REGION _machine_stack_bottom, _machine_stack_top, 0, name_machine_stack
  ly ra, 0(sp)
  yaddi sp, sp, 16
  ret

report_region:
  yaddi sp, sp, -96
  sy ra, 0(sp)
  sd a0, 16(sp)
  sd a1, 24(sp)
  sd a2, 32(sp)
  sy a3, 48(sp)
  li a0, 'R'
  call meta_byte
  ld a0, 16(sp)
  call meta_word
  ld a0, 24(sp)
  ld t0, 16(sp)
  sub a0, a0, t0
  call meta_word
  ld a0, 32(sp)
  call meta_byte
  ly a0, 48(sp)
  call length
  sd a0, 64(sp)
  call meta_byte
  ly t0, 48(sp)
  sy t0, 80(sp)
1:
  ld t2, 64(sp)
  beqz t2, 2f
  ly t1, 80(sp)
  lbu a0, 0(t1)
  yaddi t1, t1, 1
  sy t1, 80(sp)
  addi t2, t2, -1
  sd t2, 64(sp)
  call meta_byte
  j 1b
2:
  lla a0, text_region
  call print
  ly a0, 48(sp)
  call print
  li a0, ' '
  call putc
  ld a0, 16(sp)
  call print_hex
  li a0, ' '
  call putc
  ld a0, 24(sp)
  call print_hex
  lla a0, text_eol
  call print
  ly ra, 0(sp)
  yaddi sp, sp, 96
  ret

report_alloc:
  yaddi sp, sp, -32
  sy ra, 0(sp)
  sd a0, 16(sp)
  sd a1, 24(sp)
  li a0, 'A'
  call meta_byte
  ld a0, 16(sp)
  call meta_word
  ld a0, 24(sp)
  call meta_word
  lla a0, text_alloc
  call print
  ld a0, 16(sp)
  call print_hex
  li a0, ' '
  call putc
  ld a0, 24(sp)
  call print_hex
  lla a0, text_eol
  call print
  ly ra, 0(sp)
  yaddi sp, sp, 32
  ret

report_free:
  yaddi sp, sp, -32
  sy ra, 0(sp)
  sd a0, 16(sp)
  li a0, 'F'
  call meta_byte
  ld a0, 16(sp)
  call meta_word
  lla a0, text_free
  call print
  ld a0, 16(sp)
  call print_hex
  lla a0, text_eol
  call print
  ly ra, 0(sp)
  yaddi sp, sp, 32
  ret

report_violation:
  yaddi sp, sp, -48
  sy ra, 0(sp)
  sd a0, 16(sp)
  sd a1, 24(sp)
  sd a2, 32(sp)
  li a0, 'V'
  call meta_byte
  ld a0, 16(sp)
  call meta_word
  ld a0, 24(sp)
  call meta_word
  ld a0, 32(sp)
  call meta_word
  lla a0, text_violation
  call print
  ld a0, 16(sp)
  call print_hex
  lla a0, text_cause
  call print
  ld a0, 24(sp)
  call print_hex
  lla a0, text_pc
  call print
  ld a0, 32(sp)
  call print_hex
  lla a0, text_eol
  call print
  ly ra, 0(sp)
  yaddi sp, sp, 48
  ret

meta_word:
  yaddi sp, sp, -32
  sy ra, 0(sp)
  sd a0, 16(sp)
  li t0, 4
  sd t0, 24(sp)
1:
  ld a0, 16(sp)
  andi a0, a0, 0xff
  call meta_byte
  ld t0, 16(sp)
  srli t0, t0, 8
  sd t0, 16(sp)
  ld t0, 24(sp)
  addi t0, t0, -1
  sd t0, 24(sp)
  bnez t0, 1b
  ly ra, 0(sp)
  yaddi sp, sp, 32
  ret

meta_byte:
  li t0, 0x10001000
  yaddrw t0, gp, t0
1:
  lbu t1, 5(t0)
  andi t1, t1, 0x20
  beqz t1, 1b
  sb a0, 0(t0)
  ret

length:
  ymv t0, a0
1:
  lbu t1, 0(t0)
  beqz t1, 2f
  yaddi t0, t0, 1
  j 1b
2:
  sub a0, t0, a0
  ret

putc:
  li t0, 0x10000000
  yaddrw t0, gp, t0
1:
  lbu t1, 5(t0)
  andi t1, t1, 0x20
  beqz t1, 1b
  sb a0, 0(t0)
  ret

print:
  yaddi sp, sp, -32
  sy ra, 0(sp)
  sy a0, 16(sp)
1:
  ly t0, 16(sp)
  lbu a0, 0(t0)
  beqz a0, 2f
  yaddi t0, t0, 1
  sy t0, 16(sp)
  call putc
  j 1b
2:
  ly ra, 0(sp)
  yaddi sp, sp, 32
  ret

print_hex:
  yaddi sp, sp, -32
  sy ra, 0(sp)
  sd a0, 16(sp)
  li a0, '0'
  call putc
  li a0, 'x'
  call putc
  li t0, 8
  sd t0, 24(sp)
1:
  ld t0, 16(sp)
  srliw a0, t0, 28
  slliw t0, t0, 4
  sd t0, 16(sp)
  li t1, 10
  blt a0, t1, 2f
  addi a0, a0, 'a' - '0' - 10
2:
  addi a0, a0, '0'
  call putc
  ld t0, 24(sp)
  addi t0, t0, -1
  sd t0, 24(sp)
  bnez t0, 1b
  ly ra, 0(sp)
  yaddi sp, sp, 32
  ret

  .section .rodata
banner:
  .asciz "cap-riscv CHERI RV64Y memory-map example: the map goes out on uart1 at 0x10001000\r\n"
text_run:
  .asciz "CHERI RV64Y: allocating 128-bit bounded capabilities, freeing, and triggering hardware capability faults\r\n"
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
  .align 4
state_prng:
  .word 0
state_step:
  .word 0
state_viol:
  .word 0
  .align 4
slots:
  .skip 192

  .section .bss
unit_map:
  .skip 128

  .section .heap, "aw", @nobits
  .skip 8192

  .section .stacks, "aw", @nobits
  .skip 2048
