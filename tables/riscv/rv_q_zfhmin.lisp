(table rv_q_zfhmin
  {:bases [rv32 rv64], :modules [q zfhmin], :status ratified,
    :source [riscv-opcodes "a97ddb2"]})
(insn fcvt.q.h [fd fs1 rm] 0x46200053 0xfff0007f)
(insn fcvt.h.q [fd fs1 rm] 0x44300053 0xfff0007f)
