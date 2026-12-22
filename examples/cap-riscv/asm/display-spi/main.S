// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#define UART          0x10000000
#define UART_IER      1
#define UART_LSR      5
#define PLIC          0x0c000000
#define UART_SOURCE   10
#define SPI           0x10012000
#define SPI_DATA      0x00
#define SPI_CONTROL   0x04
#define SPI_STATUS    0x08
#define SELECTED      (1 << 8 | 2 | 1)
#define IDLE          (1 << 8 | 2)
#define WIDTH         160
#define HEIGHT        128
#define BARS          96
#define BALL          12
#define BALL_COLOUR   0xfd20
#define MTIMECMP      0x02004000
#define MTIME         0x0200bff8
#define PERIOD        330000
#define MIE_MTIE      (1 << 7)
#define MIE_MEIE      (1 << 11)

  .section .text.init, "ax"
  .globl _start
_start:
  la sp, _stack_top
  li s0, SPI
  li s9, UART
  la a0, banner
  call puts
  li t0, IDLE
  sw t0, SPI_CONTROL(s0)

  li t0, PLIC
  li t1, 1
  sw t1, 4 * UART_SOURCE(t0)
  li t2, PLIC + 0x2000
  li t1, 1 << UART_SOURCE
  sw t1, 0(t2)
  li t2, PLIC + 0x200000
  sw zero, 0(t2)
  li t1, 1
  sb t1, UART_IER(s9)
  li t0, MIE_MTIE | MIE_MEIE
  csrs mie, t0

  li s1, 20
  li s2, 30
  li s3, 2
  li s4, 1
  li a0, 0
  li a1, 0
  li a2, WIDTH
  li a3, HEIGHT
  call draw
  la a0, drawn
  call puts

frame:
  call sleep
  mv s5, s1
  mv s6, s2
  add s1, s1, s3
  bltz s1, 1f
  li t0, WIDTH - BALL
  ble s1, t0, 2f
1:
  neg s3, s3
  add s1, s1, s3
  add s1, s1, s3
2:
  add s2, s2, s4
  bltz s2, 3f
  li t0, BARS - BALL
  ble s2, t0, 4f
3:
  neg s4, s4
  add s2, s2, s4
  add s2, s2, s4
4:
  mv a0, s5
  ble a0, s1, 5f
  mv a0, s1
5:
  mv a1, s6
  ble a1, s2, 6f
  mv a1, s2
6:
  mv a2, s5
  bge a2, s1, 7f
  mv a2, s1
7:
  sub a2, a2, a0
  addi a2, a2, BALL
  mv a3, s6
  bge a3, s2, 8f
  mv a3, s2
8:
  sub a3, a3, a1
  addi a3, a3, BALL
  call draw
  j frame

draw:
  addi sp, sp, -32
  sw ra, 28(sp)
  sw s5, 24(sp)
  sw s6, 20(sp)
  sw s7, 16(sp)
  sw s8, 12(sp)
  sw s10, 8(sp)
  sw s11, 4(sp)
  la s10, window
  sb a0, 0(s10)
  sb a1, 1(s10)
  sb a2, 2(s10)
  sb a3, 3(s10)
  addi s11, s10, 4
  mv s5, a0
  add s7, a0, a2
  mv s6, a1
  add s8, a1, a3
row:
  lbu a0, 0(s10)
column:
  mv a1, s6
  mv t6, a0
  call colour
  srli t0, a0, 8
  sb t0, 0(s11)
  sb a0, 1(s11)
  addi s11, s11, 2
  addi a0, t6, 1
  blt a0, s7, column
  addi s6, s6, 1
  blt s6, s8, row
  mv a0, s10
  sub a1, s11, s10
  call send
  lw ra, 28(sp)
  lw s5, 24(sp)
  lw s6, 20(sp)
  lw s7, 16(sp)
  lw s8, 12(sp)
  lw s10, 8(sp)
  lw s11, 4(sp)
  addi sp, sp, 32
  ret

colour:
  sub t0, a0, s1
  sub t1, a1, s2
  li t2, BALL
  bgeu t0, t2, 1f
  bgeu t1, t2, 1f
  li a0, BALL_COLOUR
  ret
1:
  li t2, BARS
  bge a1, t2, 2f
  li t2, 20
  divu t0, a0, t2
  slli t0, t0, 1
  la t1, bars
  add t1, t1, t0
  lhu a0, 0(t1)
  ret
2:
  li t2, 5
  divu t0, a0, t2
  addi t1, a1, -BARS
  slli t1, t1, 1
  li t2, 31
  sub t2, t2, t0
  slli t0, t0, 11
  slli t1, t1, 5
  or a0, t0, t1
  or a0, a0, t2
  ret

send:
  li t0, SELECTED
  sw t0, SPI_CONTROL(s0)
1:
  lw t1, SPI_STATUS(s0)
  andi t1, t1, 4
  bnez t1, 1b
  lbu t1, 0(a0)
  sw t1, SPI_DATA(s0)
  addi a0, a0, 1
  addi a1, a1, -1
  bnez a1, 1b
2:
  lw t1, SPI_STATUS(s0)
  andi t2, t1, 2
  beqz t2, 3f
  lw t2, SPI_DATA(s0)
  j 2b
3:
  andi t1, t1, 1
  bnez t1, 2b
  li t0, IDLE
  sw t0, SPI_CONTROL(s0)
  ret

sleep:
  li t0, MTIME
1:
  lw t2, 4(t0)
  lw t1, 0(t0)
  lw t3, 4(t0)
  bne t2, t3, 1b
  li t4, PERIOD
  add t1, t1, t4
  sltu t4, t1, t4
  add t2, t2, t4
  li t0, MTIMECMP
  li t4, -1
  sw t4, 4(t0)
  sw t1, 0(t0)
  sw t2, 4(t0)
2:
  wfi
  csrr t0, mip
  andi t1, t0, MIE_MTIE
  bnez t1, 5f
  li t1, MIE_MEIE
  and t1, t0, t1
  beqz t1, 2b
  li t1, PLIC + 0x200004
  lw t2, 0(t1)
3:
  lbu t0, UART_LSR(s9)
  andi t0, t0, 1
  beqz t0, 4f
  lbu t0, 0(s9)
  li t3, 4
  bne t0, t3, 3b
  j done
4:
  sw t2, 0(t1)
  j 2b
5:
  ret

done:
  la a0, goodbye
  call puts
  la t0, tohost
  li t1, 1
  sw t1, 0(t0)
  sw zero, 4(t0)
6:
  j 6b

putc:
  lbu t0, UART_LSR(s9)
  andi t0, t0, 0x20
  beqz t0, putc
  sb a0, 0(s9)
  ret

puts:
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

  .section .rodata
  .align 1
bars:
  .half 0xffff, 0xffe0, 0x07ff, 0x07e0, 0xf81f, 0xf800, 0x001f, 0x0000
banner:
  .asciz "cap-riscv display example: a 160 x 128 RGB 5-6-5 display at SPI chip select 1\r\n"
drawn:
  .asciz "display: first frame sent; bouncing the ball\r\n"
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

  .section .bss
window:
  .skip 4 + WIDTH * HEIGHT * 2
