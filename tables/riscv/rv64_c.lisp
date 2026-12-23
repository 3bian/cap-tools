(table rv64_c {:bases rv64, :modules c, :status ratified, :source [riscv-opcodes "a97ddb2"]})
(insn c.ld [rd_p rs1_p c_uimm8lo c_uimm8hi] 0x6000 0xe003 {:compresses ld, :from [0 1 2]})
(insn c.sd [rs1_p rs2_p c_uimm8hi c_uimm8lo] 0xe000 0xe003 {:compresses sd, :from [0 1 2]})
(insn c.addiw [rd_rs1_n0 c_imm6lo c_imm6hi] 0x2001 0xe003
  {:compresses addiw, :from [0 2], :equal [0 1]})
(insn c.srli [rd_rs1_p c_nzuimm6lo c_nzuimm6hi] 0x8001 0xec03
  {:compresses srli, :from [0 2], :equal [0 1]})
(insn c.srai [rd_rs1_p c_nzuimm6lo c_nzuimm6hi] 0x8401 0xec03
  {:compresses srai, :from [0 2], :equal [0 1]})
(insn c.subw [rd_rs1_p rs2_p] 0x9c01 0xfc63 {:compresses subw, :from [0 2], :equal [0 1]})
(insn c.addw [rd_rs1_p rs2_p] 0x9c21 0xfc63 {:compresses addw, :from [0 2], :equal [0 1]}
  {:compresses addw, :from [0 1], :equal [0 2]})
(insn c.slli [rd_rs1_n0 c_nzuimm6hi c_nzuimm6lo] 0x0002 0xe003
  {:compresses slli, :from [0 2], :equal [0 1]})
(insn c.ldsp [rd_n0 c_uimm9sphi c_uimm9splo] 0x6002 0xe003
  {:compresses ld, :from [0 sp 2], :fixed [[1 2]]})
(insn c.sdsp [c_rs2 c_uimm9sp_s] 0xe002 0xe003 {:compresses sd, :from [0 sp 2], :fixed [[1 2]]})
