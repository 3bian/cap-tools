(table rv_svinval {:bases [rv32 rv64], :modules svinval, :status ratified, :source [riscv-opcodes "a97ddb2"]})
(insn sinval.vma [rs1 rs2] #x16000073 #xfe007fff)
(insn sfence.w.inval [] #x18000073 #xffffffff)
(insn sfence.inval.ir [] #x18100073 #xffffffff)
