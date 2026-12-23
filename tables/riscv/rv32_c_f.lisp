(table rv32_c_f
  {:bases rv32, :modules [c f], :status ratified, :source [riscv-opcodes "a97ddb2"]})
(insn c.flw [fd_p rs1_p c_uimm7lo c_uimm7hi] 0x6000 0xe003 {:compresses flw, :from [0 1 2]})
(insn c.fsw [rs1_p fs2_p c_uimm7lo c_uimm7hi] 0xe000 0xe003 {:compresses fsw, :from [0 1 2]})
(insn c.flwsp [fd c_uimm8sphi c_uimm8splo] 0x6002 0xe003
  {:compresses flw, :from [0 sp 2], :fixed [[1 2]]})
(insn c.fswsp [c_fs2 c_uimm8sp_s] 0xe002 0xe003
  {:compresses fsw, :from [0 sp 2], :fixed [[1 2]]})
