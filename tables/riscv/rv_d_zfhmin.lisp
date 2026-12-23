(table rv_d_zfhmin
  {:bases [rv32 rv64], :modules [d zfhmin], :status ratified,
    :source [riscv-opcodes "a97ddb2"]})
(insn fcvt.d.h [fd fs1 rm] 0x42200053 0xfff0007f)
(insn fcvt.h.d [fd fs1 rm] 0x44100053 0xfff0007f)
