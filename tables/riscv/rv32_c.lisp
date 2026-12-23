(table rv32_c {:bases rv32, :modules c, :status ratified, :source [riscv-opcodes "a97ddb2"]})
(insn c.jal [c_imm12] 0x2001 0xe003 {:compresses jal, :from [1], :fixed [[0 1]]})
(alias c.srli [rd_rs1_p c_nzuimm5] 0x8001 0xfc03 {:of rv64_c::c.srli})
(alias c.srai [rd_rs1_p c_nzuimm5] 0x8401 0xfc03 {:of rv64_c::c.srai})
(alias c.slli [rd_rs1_n0 c_nzuimm6lo] 0x0002 0xf003 {:of rv64_c::c.slli})
(alias c.srli_rv32 [rd_rs1_p c_nzuimm5] 0x8001 0xfc03 {:of rv64_c::c.srli}
  {:compresses srli, :from [0 2], :equal [0 1]})
(alias c.srai_rv32 [rd_rs1_p c_nzuimm5] 0x8401 0xfc03 {:of rv64_c::c.srai}
  {:compresses srai, :from [0 2], :equal [0 1]})
(alias c.slli_rv32 [rd_rs1_n0 c_nzuimm6lo] 0x0002 0xf003 {:of rv64_c::c.slli}
  {:compresses slli, :from [0 2], :equal [0 1]})
