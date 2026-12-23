(table rv_f_zfa
  {:bases [rv32 rv64], :modules [f zfa], :status ratified, :source [riscv-opcodes "a97ddb2"]})
(insn fli.s [fd rs1] 0xf0100053 0xfff0707f)
(insn fminm.s [fd fs1 fs2] 0x28002053 0xfe00707f)
(insn fmaxm.s [fd fs1 fs2] 0x28003053 0xfe00707f)
(insn fround.s [fd fs1 rm] 0x40400053 0xfff0007f)
(insn froundnx.s [fd fs1 rm] 0x40500053 0xfff0007f)
(insn fleq.s [rd fs1 fs2] 0xa0004053 0xfe00707f)
(insn fltq.s [rd fs1 fs2] 0xa0005053 0xfe00707f)
