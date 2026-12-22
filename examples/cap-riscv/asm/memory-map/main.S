// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#define UART0         0x10000000
#define META          0x10001000
#define UART_LSR      5
#define MTIMECMP      0x02004000
#define MTIME         0x0200bff8
#define UNIT          64
#define UNITS         128
#define SLOTS         6
#define SLOT_BYTES    12
#define PAUSE         1500000
#define TOR_RX        0x0d
#define TOR_RW        0x0b

#define SYS_ALLOC     1
#define SYS_FREE      2
#define SYS_SLEEP     3
#define SYS_PRINT     4

  .section .text.init, "ax"
  .globl _start
_start:
  la sp, _machine_stack_top
  la t0, trap
  csrw mtvec, t0
  li t0, MTIMECMP
  li t1, -1
  sw t1, 0(t0)
  sw t1, 4(t0)
  la a0, banner
  call print
  call report_regions
  call pmp_sync

  la t0, _machine_stack_top
  csrw mscratch, t0
  li t0, 0x1800
  csrc mstatus, t0
  la t0, user_main
  csrw mepc, t0
  li t0, 1 << 7
  csrs mie, t0
  la sp, _user_stack_top
  mret

  .align 2
trap:
  csrrw sp, mscratch, sp
  addi sp, sp, -64
  sw ra, 0(sp)
  sw t0, 4(sp)
  sw t1, 8(sp)
  sw t2, 12(sp)
  sw t3, 16(sp)
  sw t4, 20(sp)
  sw t5, 24(sp)
  sw t6, 28(sp)
  sw a0, 32(sp)
  sw a1, 36(sp)
  sw a2, 40(sp)
  sw a3, 44(sp)
  sw a4, 48(sp)
  sw a5, 52(sp)
  sw a6, 56(sp)
  sw a7, 60(sp)
  csrr t0, mcause
  bltz t0, interrupt
  li t1, 8
  beq t0, t1, system_call
  li t1, 5
  beq t0, t1, violation
  li t1, 7
  beq t0, t1, violation
  csrr a0, mtval
  csrr a1, mcause
  csrr a2, mepc
  call report_violation
  la t0, tohost
  li t1, (2 << 1) | 1
  sw t1, 0(t0)
  sw zero, 4(t0)
1:
  j 1b

violation:
  csrr a0, mtval
  csrr a1, mcause
  csrr a2, mepc
  call report_violation
  csrr t0, mepc
  lhu t1, 0(t0)
  andi t1, t1, 3
  li t2, 3
  addi t0, t0, 2
  bne t1, t2, 1f
  addi t0, t0, 2
1:
  csrw mepc, t0
  j trap_return

interrupt:
  li t0, MTIMECMP
  li t1, -1
  sw t1, 0(t0)
  sw t1, 4(t0)
  j trap_return

system_call:
  csrr t0, mepc
  addi t0, t0, 4
  csrw mepc, t0
  li t1, SYS_ALLOC
  beq a7, t1, system_alloc
  li t1, SYS_FREE
  beq a7, t1, system_free
  li t1, SYS_SLEEP
  beq a7, t1, system_sleep
  li t1, SYS_PRINT
  beq a7, t1, system_print
  li t0, -1
  sw t0, 32(sp)

trap_return:
  lw ra, 0(sp)
  lw t0, 4(sp)
  lw t1, 8(sp)
  lw t2, 12(sp)
  lw t3, 16(sp)
  lw t4, 20(sp)
  lw t5, 24(sp)
  lw t6, 28(sp)
  lw a0, 32(sp)
  lw a1, 36(sp)
  lw a2, 40(sp)
  lw a3, 44(sp)
  lw a4, 48(sp)
  lw a5, 52(sp)
  lw a6, 56(sp)
  lw a7, 60(sp)
  addi sp, sp, 64
  csrrw sp, mscratch, sp
  mret

system_alloc:
  beqz a0, alloc_failed
  addi t0, a0, 3
  andi t0, t0, -4
  addi t1, t0, UNIT - 1
  srli t1, t1, 6
  addi t1, t1, 1
  la t2, slots
  li t3, 0
1:
  lw t4, 0(t2)
  beqz t4, 2f
  addi t2, t2, SLOT_BYTES
  addi t3, t3, 1
  li t5, SLOTS
  blt t3, t5, 1b
  j alloc_failed
2:
  la t4, unit_map
  li t5, 0
  li t6, 0
3:
  li a1, UNITS
  bge t5, a1, alloc_failed
  add a1, t4, t5
  lbu a1, 0(a1)
  addi t5, t5, 1
  bnez a1, 4f
  addi t6, t6, 1
  beq t6, t1, 5f
  j 3b
4:
  li t6, 0
  j 3b
5:
  sub a2, t5, t1
  add a3, t4, a2
  mv a4, t1
  li a5, 1
6:
  sb a5, 0(a3)
  addi a3, a3, 1
  addi a4, a4, -1
  bnez a4, 6b
  la a3, _heap_start
  slli a2, a2, 6
  add a3, a3, a2
  sw a3, 0(t2)
  sw t1, 4(t2)
  sw t0, 8(t2)
  sw a3, 32(sp)
  mv a0, a3
  mv a1, t0
  call report_alloc
  call pmp_sync
  j trap_return
alloc_failed:
  sw zero, 32(sp)
  j trap_return

system_free:
  beqz a0, free_failed
  la t2, slots
  li t3, 0
1:
  lw t4, 0(t2)
  beq t4, a0, 2f
  addi t2, t2, SLOT_BYTES
  addi t3, t3, 1
  li t5, SLOTS
  blt t3, t5, 1b
free_failed:
  li t0, -1
  sw t0, 32(sp)
  j trap_return
2:
  la t5, _heap_start
  sub t5, t4, t5
  srli t5, t5, 6
  la t6, unit_map
  add t6, t6, t5
  lw t5, 4(t2)
3:
  sb zero, 0(t6)
  addi t6, t6, 1
  addi t5, t5, -1
  bnez t5, 3b
  sw zero, 0(t2)
  sw zero, 4(t2)
  sw zero, 8(t2)
  sw zero, 32(sp)
  call report_free
  call pmp_sync
  j trap_return

system_sleep:
  li t0, MTIME
1:
  lw t2, 4(t0)
  lw t1, 0(t0)
  lw t3, 4(t0)
  bne t2, t3, 1b
  add t1, t1, a0
  sltu t4, t1, a0
  add t2, t2, t4
  li t0, MTIMECMP
  li t4, -1
  sw t4, 4(t0)
  sw t1, 0(t0)
  sw t2, 4(t0)
2:
  wfi
  csrr t1, mip
  andi t1, t1, 1 << 7
  beqz t1, 2b
  sw t4, 0(t0)
  sw t4, 4(t0)
  j trap_return

system_print:
  call print
  j trap_return

.macro SLOT index, low, high
  lw t0, SLOT_BYTES * \index(t2)
  lw t1, SLOT_BYTES * \index + 8(t2)
  add t1, t0, t1
  srli t0, t0, 2
  srli t1, t1, 2
  csrw \low, t0
  csrw \high, t1
.endm

.macro CONFIGURATION first, second, register
  li t3, 0
  lw t0, SLOT_BYTES * \first(t2)
  beqz t0, 1f
  li t1, TOR_RW << 8
  or t3, t3, t1
1:
  lw t0, SLOT_BYTES * \second(t2)
  beqz t0, 2f
  li t1, TOR_RW << 24
  or t3, t3, t1
2:
  csrw \register, t3
.endm

pmp_sync:
  la t0, _text_start
  srli t0, t0, 2
  csrw pmpaddr0, t0
  la t0, _text_end
  srli t0, t0, 2
  csrw pmpaddr1, t0
  la t0, _user_stack_bottom
  srli t0, t0, 2
  csrw pmpaddr2, t0
  la t0, _user_stack_top
  srli t0, t0, 2
  csrw pmpaddr3, t0
  li t0, (TOR_RW << 24) | (TOR_RX << 8)
  csrw pmpcfg0, t0
  la t2, slots
  SLOT 0, pmpaddr4, pmpaddr5
  SLOT 1, pmpaddr6, pmpaddr7
  SLOT 2, pmpaddr8, pmpaddr9
  SLOT 3, pmpaddr10, pmpaddr11
  SLOT 4, pmpaddr12, pmpaddr13
  SLOT 5, pmpaddr14, pmpaddr15
  CONFIGURATION 0, 1, pmpcfg1
  CONFIGURATION 2, 3, pmpcfg2
  CONFIGURATION 4, 5, pmpcfg3
  ret

.macro REGION start, end, flags, name
  la a0, \start
  la a1, \end
  li a2, \flags
  la a3, \name
  call report_region
.endm

report_regions:
  addi sp, sp, -16
  sw ra, 12(sp)
  li a0, 'B'
  call meta_byte
  REGION _text_start, _text_end, 5, name_text
  REGION _data_start, _data_end, 0, name_data
  REGION _bss_start, _bss_end, 0, name_bss
  REGION _heap_start, _heap_end, 8, name_heap
  REGION _user_stack_bottom, _user_stack_top, 3, name_user_stack
  REGION _machine_stack_bottom, _machine_stack_top, 0, name_machine_stack
  lw ra, 12(sp)
  addi sp, sp, 16
  ret

report_region:
  addi sp, sp, -32
  sw ra, 28(sp)
  sw a0, 24(sp)
  sw a1, 20(sp)
  sw a2, 16(sp)
  sw a3, 12(sp)
  li a0, 'R'
  call meta_byte
  lw a0, 24(sp)
  call meta_word
  lw a0, 20(sp)
  lw t0, 24(sp)
  sub a0, a0, t0
  call meta_word
  lw a0, 16(sp)
  call meta_byte
  lw a0, 12(sp)
  call length
  sw a0, 8(sp)
  call meta_byte
  lw t1, 12(sp)
  lw t2, 8(sp)
1:
  beqz t2, 2f
  lbu a0, 0(t1)
  call meta_byte
  addi t1, t1, 1
  addi t2, t2, -1
  j 1b
2:
  la a0, text_region
  call print
  lw a0, 12(sp)
  call print
  li a0, ' '
  call putc
  lw a0, 24(sp)
  call print_hex
  li a0, ' '
  call putc
  lw a0, 20(sp)
  call print_hex
  la a0, text_end_of_line
  call print
  lw ra, 28(sp)
  addi sp, sp, 32
  ret

report_alloc:
  addi sp, sp, -16
  sw ra, 12(sp)
  sw a0, 8(sp)
  sw a1, 4(sp)
  li a0, 'A'
  call meta_byte
  lw a0, 8(sp)
  call meta_word
  lw a0, 4(sp)
  call meta_word
  la a0, text_alloc
  call print
  lw a0, 8(sp)
  call print_hex
  li a0, ' '
  call putc
  lw a0, 4(sp)
  call print_hex
  la a0, text_end_of_line
  call print
  lw ra, 12(sp)
  addi sp, sp, 16
  ret

report_free:
  addi sp, sp, -16
  sw ra, 12(sp)
  sw a0, 8(sp)
  li a0, 'F'
  call meta_byte
  lw a0, 8(sp)
  call meta_word
  la a0, text_free
  call print
  lw a0, 8(sp)
  call print_hex
  la a0, text_end_of_line
  call print
  lw ra, 12(sp)
  addi sp, sp, 16
  ret

report_violation:
  addi sp, sp, -16
  sw ra, 12(sp)
  sw a0, 8(sp)
  sw a1, 4(sp)
  sw a2, 0(sp)
  li a0, 'V'
  call meta_byte
  lw a0, 8(sp)
  call meta_word
  lw a0, 4(sp)
  call meta_word
  lw a0, 0(sp)
  call meta_word
  la a0, text_violation
  call print
  lw a0, 8(sp)
  call print_hex
  la a0, text_cause
  call print
  lw a0, 4(sp)
  call print_hex
  la a0, text_pc
  call print
  lw a0, 0(sp)
  call print_hex
  la a0, text_end_of_line
  call print
  lw ra, 12(sp)
  addi sp, sp, 16
  ret

meta_word:
  mv t5, ra
  mv t6, a0
  li t4, 4
1:
  andi a0, t6, 0xff
  call meta_byte
  srli t6, t6, 8
  addi t4, t4, -1
  bnez t4, 1b
  mv ra, t5
  ret

meta_byte:
  li t0, META
1:
  lbu t0, UART_LSR(t0)
  andi t0, t0, 0x20
  beqz t0, 2f
  li t0, META
  sb a0, 0(t0)
  ret
2:
  li t0, META
  j 1b

length:
  mv t0, a0
1:
  lbu t1, 0(t0)
  beqz t1, 2f
  addi t0, t0, 1
  j 1b
2:
  sub a0, t0, a0
  ret

putc:
  li t0, UART0
  lbu t0, UART_LSR(t0)
  andi t0, t0, 0x20
  beqz t0, putc
  li t0, UART0
  sb a0, 0(t0)
  ret

print:
  mv t2, ra
  mv t3, a0
1:
  lbu a0, 0(t3)
  beqz a0, 2f
  call putc
  addi t3, t3, 1
  j 1b
2:
  mv ra, t2
  ret

print_hex:
  mv t5, ra
  mv t6, a0
  li a0, '0'
  call putc
  li a0, 'x'
  call putc
  li t4, 8
1:
  srli a0, t6, 28
  slli t6, t6, 4
  li t1, 10
  blt a0, t1, 2f
  addi a0, a0, 'a' - '0' - 10
2:
  addi a0, a0, '0'
  call putc
  addi t4, t4, -1
  bnez t4, 1b
  mv ra, t5
  ret

  .align 2
user_main:
  addi sp, sp, -48
  mv s2, sp
  li t0, 0
1:
  add t1, s2, t0
  sw zero, 0(t1)
  addi t0, t0, 4
  li t1, 48
  blt t0, t1, 1b
  li s0, 2463534242
  li s1, 0
  li s3, 0
  la a0, text_user
  li a7, SYS_PRINT
  ecall

step:
  addi s1, s1, 1
  call random
  mv s4, a0
  li t0, 7
  remu t0, s1, t0
  beqz t0, break_a_rule
  andi t0, s4, 3
  li t1, 3
  beq t0, t1, free_one

allocate_one:
  call empty_entry
  beqz a0, free_one
  mv s5, a0
  srli t0, s4, 8
  li t1, 7
  remu t0, t0, t1
  addi t0, t0, 1
  li t1, 48
  mul s6, t0, t1
  mv a0, s6
  li a7, SYS_ALLOC
  ecall
  beqz a0, free_one
  sw a0, 0(s5)
  sw s6, 4(s5)
  li t0, 0
2:
  add t1, a0, t0
  sw s1, 0(t1)
  addi t0, t0, 4
  blt t0, s6, 2b
  j pause

free_one:
  srli t0, s4, 16
  li t1, 6
  remu t0, t0, t1
  li t2, 6
3:
  slli t1, t0, 3
  add t1, s2, t1
  lw a0, 0(t1)
  bnez a0, 4f
  addi t0, t0, 1
  li t3, 6
  bne t0, t3, 5f
  li t0, 0
5:
  addi t2, t2, -1
  bnez t2, 3b
  j pause
4:
  sw zero, 0(t1)
  sw zero, 4(t1)
  li a7, SYS_FREE
  ecall
  j pause

break_a_rule:
  li t0, 3
  remu t0, s3, t0
  addi s3, s3, 1
  beqz t0, overflow
  li t1, 1
  beq t0, t1, use_after_free
  la t0, slots
  lw t1, 0(t0)
  j pause

overflow:
  li t0, 0
6:
  slli t1, t0, 3
  add t1, s2, t1
  lw a0, 0(t1)
  bnez a0, 7f
  addi t0, t0, 1
  li t2, 6
  blt t0, t2, 6b
  j use_after_free
7:
  lw t2, 4(t1)
  add t2, a0, t2
  sw s1, 0(t2)
  j pause

use_after_free:
  li a0, 64
  li a7, SYS_ALLOC
  ecall
  beqz a0, pause
  mv s5, a0
  sw s1, 0(s5)
  li a7, SYS_FREE
  ecall
  sw s1, 0(s5)

pause:
  li a0, PAUSE
  li a7, SYS_SLEEP
  ecall
  j step

empty_entry:
  li t0, 0
1:
  slli t1, t0, 3
  add a0, s2, t1
  lw t1, 0(a0)
  beqz t1, 2f
  addi t0, t0, 1
  li t1, 6
  blt t0, t1, 1b
  li a0, 0
2:
  ret

random:
  slli t0, s0, 13
  xor s0, s0, t0
  srli t0, s0, 17
  xor s0, s0, t0
  slli t0, s0, 5
  xor s0, s0, t0
  mv a0, s0
  ret

  .section .rodata
banner:
  .asciz "cap-riscv memory-map example: the map goes out on uart1 at 0x10001000\r\n"
text_user:
  .asciz "user mode: allocating, freeing and, now and then, breaking a rule\r\n"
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
text_end_of_line:
  .asciz "\r\n"
name_text:
  .asciz "code"
name_data:
  .asciz "data"
name_bss:
  .asciz "bss"
name_heap:
  .asciz "heap"
name_user_stack:
  .asciz "user stack"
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
  .align 2
slots:
  .skip SLOTS * SLOT_BYTES

  .section .bss
unit_map:
  .skip UNITS
