(table rv_svinval
  {:bases [rv32 rv64], :modules svinval, :status ratified, :source [riscv-opcodes "a97ddb2"]})
(insn sinval.vma [rs1 rs2] 0x16000073 0xfe007fff)
(insn sfence.w.inval [] 0x18000073 0xffffffff)
(insn sfence.inval.ir [] 0x18100073 0xffffffff)
