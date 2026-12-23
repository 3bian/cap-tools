(table rv_q_zfa
  {:bases [rv32 rv64], :modules [q zfa], :status ratified, :source [riscv-opcodes "a97ddb2"]})
(insn fli.q [fd rs1] 0xf6100053 0xfff0707f)
(insn fminm.q [fd fs1 fs2] 0x2e002053 0xfe00707f)
(insn fmaxm.q [fd fs1 fs2] 0x2e003053 0xfe00707f)
(insn fround.q [fd fs1 rm] 0x46400053 0xfff0007f)
(insn froundnx.q [fd fs1 rm] 0x46500053 0xfff0007f)
(insn fleq.q [rd fs1 fs2] 0xa6004053 0xfe00707f)
(insn fltq.q [rd fs1 fs2] 0xa6005053 0xfe00707f)
