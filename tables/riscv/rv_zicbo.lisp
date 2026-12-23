(table rv_zicbo
  {:bases [rv32 rv64], :modules zicbo, :status ratified, :source [riscv-opcodes "a97ddb2"]})
(insn cbo.clean [rs1] 0x0010200f 0xfff07fff)
(insn cbo.flush [rs1] 0x0020200f 0xfff07fff)
(insn cbo.inval [rs1] 0x0000200f 0xfff07fff)
(insn cbo.zero [rs1] 0x0040200f 0xfff07fff)
(alias prefetch.i [rs1 imm12hi] 0x00006013 0x01f07fff {:of rv_i::ori})
(alias prefetch.r [rs1 imm12hi] 0x00106013 0x01f07fff {:of rv_i::ori})
(alias prefetch.w [rs1 imm12hi] 0x00306013 0x01f07fff {:of rv_i::ori})
