// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#define UART          0x10000000
#define UART_IER      1
#define UART_LSR      5
#define PLIC          0x0c000000
#define UART_SOURCE   10
#define I2C           0x10011000
#define I2C_ADDRESS   0x00
#define I2C_DATA      0x04
#define I2C_COMMAND   0x08
#define I2C_COUNT     0x0c
#define I2C_STATUS    0x10
#define SENSOR        0x48
#define MTIMECMP      0x02004000
#define MTIME         0x0200bff8
#define PERIOD        5000000
#define MIE_MTIE      (1 << 7)
#define MIE_MEIE      (1 << 11)

  .section .text.init, "ax"
  .globl _start
_start:
  la sp, _stack_top
  li s0, UART
  li s1, I2C
  la a0, banner
  call puts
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
  li t0, MIE_MTIE | MIE_MEIE
  csrs mie, t0

read_sensor:
  li t0, SENSOR
  sw t0, I2C_ADDRESS(s1)
  sw zero, I2C_DATA(s1)
  li t0, 2
  sw t0, I2C_COUNT(s1)
  li t0, 3
  sw t0, I2C_COMMAND(s1)
1:
  lw t0, I2C_STATUS(s1)
  andi t1, t0, 1
  bnez t1, 1b
  andi t1, t0, 0x12
  beqz t1, 2f
  la a0, no_answer
  call puts
  j sleep
2:
  lw t0, I2C_DATA(s1)
  lw t1, I2C_DATA(s1)
  slli t0, t0, 24
  slli t1, t1, 16
  or t0, t0, t1
  srai s2, t0, 23
  la a0, label
  call puts
  bgez s2, 3f
  li a0, '-'
  call putc
  neg s2, s2
3:
  srli a0, s2, 1
  call put_decimal
  li a0, '.'
  call putc
  andi t0, s2, 1
  li a0, '0'
  beqz t0, 4f
  li a0, '5'
4:
  call putc
  la a0, unit
  call puts

sleep:
  li t0, MTIME
5:
  lw t2, 4(t0)
  lw t1, 0(t0)
  lw t3, 4(t0)
  bne t2, t3, 5b
  li t4, PERIOD
  add t1, t1, t4
  sltu t4, t1, t4
  add t2, t2, t4
  li t0, MTIMECMP
  li t4, -1
  sw t4, 4(t0)
  sw t1, 0(t0)
  sw t2, 4(t0)
6:
  wfi
  csrr t0, mip
  andi t1, t0, MIE_MTIE
  bnez t1, read_sensor
  li t1, MIE_MEIE
  and t1, t0, t1
  beqz t1, 6b
  li t1, PLIC + 0x200004
  lw t2, 0(t1)
7:
  lbu t0, UART_LSR(s0)
  andi t0, t0, 1
  beqz t0, 8f
  lbu t0, 0(s0)
  li t3, 4
  bne t0, t3, 7b
  j done
8:
  sw t2, 0(t1)
  j 6b

done:
  la a0, goodbye
  call puts
  la t0, tohost
  li t1, 1
  sw t1, 0(t0)
  sw zero, 4(t0)
12:
  j 12b

put_decimal:
  addi sp, sp, -16
  sw ra, 12(sp)
  mv t5, sp
  addi t5, t5, 11
  sb zero, 0(t5)
  li t6, 10
9:
  remu t0, a0, t6
  divu a0, a0, t6
  addi t0, t0, '0'
  addi t5, t5, -1
  sb t0, 0(t5)
  bnez a0, 9b
  mv a0, t5
  call puts
  lw ra, 12(sp)
  addi sp, sp, 16
  ret

putc:
  lbu t0, UART_LSR(s0)
  andi t0, t0, 0x20
  beqz t0, putc
  sb a0, 0(s0)
  ret

puts:
  mv t2, ra
  mv t3, a0
10:
  lbu a0, 0(t3)
  beqz a0, 11f
  call putc
  addi t3, t3, 1
  j 10b
11:
  mv ra, t2
  ret

  .section .rodata
banner:
  .asciz "cap-riscv sensor example: reading the LM75-style sensor at I2C 0x48\r\n"
label:
  .asciz "temperature: "
unit:
  .asciz " C\r\n"
no_answer:
  .asciz "temperature: no answer from 0x48\r\n"
goodbye:
  .asciz "bye\r\n"

  .section .tohost, "aw", @progbits
  .align 3
  .globl tohost
tohost:
  .dword 0
  .globl fromhost
fromhost:
  .dword 0
