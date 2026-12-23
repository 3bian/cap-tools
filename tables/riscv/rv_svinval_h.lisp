(table rv_svinval_h
  {:bases [rv32 rv64], :modules [svinval h], :status ratified,
    :source [riscv-opcodes "a97ddb2"]})
(insn hinval.vvma [rs1 rs2] 0x26000073 0xfe007fff)
(insn hinval.gvma [rs1 rs2] 0x66000073 0xfe007fff)
