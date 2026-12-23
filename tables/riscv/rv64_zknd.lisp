(table rv64_zknd
  {:bases rv64, :modules zknd, :status ratified, :source [riscv-opcodes "a97ddb2"]})
(insn aes64dsm [rd rs1 rs2] 0x3e000033 0xfe00707f)
(insn aes64ds [rd rs1 rs2] 0x3a000033 0xfe00707f)
(insn aes64ks1i [rd rs1 rnum] 0x31001013 0xff00707f)
(insn aes64im [rd rs1] 0x30001013 0xfff0707f)
(insn aes64ks2 [rd rs1 rs2] 0x7e000033 0xfe00707f)
