(table rv_zfh_zfa
  {:bases [rv32 rv64], :modules [zfh zfa], :status ratified, :source [riscv-opcodes "a97ddb2"]})
(insn fli.h [fd rs1] 0xf4100053 0xfff0707f)
(insn fminm.h [fd fs1 fs2] 0x2c002053 0xfe00707f)
(insn fmaxm.h [fd fs1 fs2] 0x2c003053 0xfe00707f)
(insn fround.h [fd fs1 rm] 0x44400053 0xfff0007f)
(insn froundnx.h [fd fs1 rm] 0x44500053 0xfff0007f)
(insn fleq.h [rd fs1 fs2] 0xa4004053 0xfe00707f)
(insn fltq.h [rd fs1 fs2] 0xa4005053 0xfe00707f)
