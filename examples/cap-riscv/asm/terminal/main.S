// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#define UART        0x10000000
#define UART_DATA   0
#define UART_IER    1
#define UART_LSR    5
#define PLIC        0x0c000000
#define UART_SOURCE 10
#define MIE_MEIE    (1 << 11)

  .section .text.init, "ax"
  .globl _start
_start:
  la sp, _stack_top
  li s0, UART

  li t0, PLIC
  li t1, 1
  sw t1, 4 * UART_SOURCE(t0)
  li t2, PLIC + 0x2000
  li t1, 1 << UART_SOURCE
  sw t1, 0(t2)
  li t2, PLIC + 0x200000
  sw zero, 0(t2)
  li t1, 1
  sb t1, UART_IER(s0)
  li t1, MIE_MEIE
  csrs mie, t1

  la a0, banner
  call puts

next_key:
  call getc
  li t0, 4
  beq a0, t0, done
  li t0, '\r'
  beq a0, t0, new_line
  li t0, '\n'
  beq a0, t0, new_line
  li t0, 0x7f
  beq a0, t0, rub_out
  li t0, 0x08
  beq a0, t0, rub_out
  call putc
  j next_key
new_line:
  la a0, prompt
  call puts
  j next_key
rub_out:
  la a0, erase
  call puts
  j next_key

done:
  la a0, goodbye
  call puts
  la t0, tohost
  li t1, 1
  sw t1, 0(t0)
  sw zero, 4(t0)
1:
  j 1b

getc:
  lbu t0, UART_LSR(s0)
  andi t0, t0, 1
  bnez t0, 2f
5:
  wfi
  csrr t0, mip
  li t1, MIE_MEIE
  and t0, t0, t1
  beqz t0, 5b
  li t1, PLIC + 0x200004
  lw t2, 0(t1)
  sw t2, 0(t1)
  j getc
2:
  lbu a0, UART_DATA(s0)
  ret

putc:
  lbu t0, UART_LSR(s0)
  andi t0, t0, 0x20
  beqz t0, putc
  sb a0, UART_DATA(s0)
  ret

puts:
  mv t2, ra
  mv t3, a0
3:
  lbu a0, 0(t3)
  beqz a0, 4f
  call putc
  addi t3, t3, 1
  j 3b
4:
  mv ra, t2
  ret

  .section .rodata
banner:
  .asciz "\r\ncap-riscv terminal example\r\nType, and the guest echoes it. Ctrl-D ends the run.\r\n> "
prompt:
  .asciz "\r\n> "
erase:
  .asciz "\b \b"
goodbye:
  .asciz "\r\nbye\r\n"

  .section .tohost, "aw", @progbits
  .align 3
  .globl tohost
tohost:
  .dword 0
  .globl fromhost
fromhost:
  .dword 0
