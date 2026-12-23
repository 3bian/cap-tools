(table rv_c
  {:bases [rv32 rv64], :modules c, :status ratified, :source [riscv-opcodes "a97ddb2"]})
(insn c.addi4spn [rd_p c_nzuimm10] 0x0000 0xe003
  {:compresses addi, :from [0 sp 2], :fixed [[1 2]]})
(insn c.lw [rd_p rs1_p c_uimm7lo c_uimm7hi] 0x4000 0xe003 {:compresses lw, :from [0 1 2]})
(insn c.sw [rs1_p rs2_p c_uimm7lo c_uimm7hi] 0xc000 0xe003 {:compresses sw, :from [0 1 2]})
(insn c.nop [] 0x0001 0xffff {:compresses addi, :fixed [[0 0] [1 0] [2 0]]})
(insn c.nop [c_nzimm6hi c_nzimm6lo] 0x0001 0xef83)
(insn c.addi [rd_rs1_n0 c_nzimm6lo c_nzimm6hi] 0x0001 0xe003
  {:compresses addi, :from [0 2], :equal [0 1]})
(insn c.li [rd_n0 c_imm6lo c_imm6hi] 0x4001 0xe003
  {:compresses addi, :from [0 2], :fixed [[1 0]]})
(insn c.addi16sp [c_nzimm10hi c_nzimm10lo] 0x6101 0xef83
  {:compresses addi, :from [sp 2], :fixed [[0 2] [1 2]]})
(insn c.lui [rd_n2 c_nzimm18hi c_nzimm18lo] 0x6001 0xe003 {:compresses lui, :from [0 1]})
(insn c.andi [rd_rs1_p c_imm6hi c_imm6lo] 0x8801 0xec03
  {:compresses andi, :from [0 2], :equal [0 1]})
(insn c.sub [rd_rs1_p rs2_p] 0x8c01 0xfc63 {:compresses sub, :from [0 2], :equal [0 1]})
(insn c.xor [rd_rs1_p rs2_p] 0x8c21 0xfc63 {:compresses xor, :from [0 2], :equal [0 1]}
  {:compresses xor, :from [0 1], :equal [0 2]})
(insn c.or [rd_rs1_p rs2_p] 0x8c41 0xfc63 {:compresses or, :from [0 2], :equal [0 1]}
  {:compresses or, :from [0 1], :equal [0 2]})
(insn c.and [rd_rs1_p rs2_p] 0x8c61 0xfc63 {:compresses and, :from [0 2], :equal [0 1]}
  {:compresses and, :from [0 1], :equal [0 2]})
(insn c.j [c_imm12] 0xa001 0xe003 {:compresses jal, :from [1], :fixed [[0 0]]}
  {:compresses cjal, :from [1], :fixed [[0 0]]})
(insn c.beqz [rs1_p c_bimm9lo c_bimm9hi] 0xc001 0xe003
  {:compresses beq, :from [0 2], :fixed [[1 0]]})
(insn c.bnez [rs1_p c_bimm9lo c_bimm9hi] 0xe001 0xe003
  {:compresses bne, :from [0 2], :fixed [[1 0]]})
(insn c.lwsp [rd_n0 c_uimm8sphi c_uimm8splo] 0x4002 0xe003
  {:compresses lw, :from [0 sp 2], :fixed [[1 2]]})
(insn c.jr [rs1_n0] 0x8002 0xf07f {:compresses jalr, :from [1], :fixed [[0 0] [2 0]]})
(insn c.mv [rd_n0 c_rs2_n0] 0x8002 0xf003 {:compresses addi, :from [0 1], :fixed [[2 0]]}
  {:compresses add, :from [0 2], :fixed [[1 0]]})
(insn c.ebreak [] 0x9002 0xffff {:compresses ebreak})
(insn c.jalr [c_rs1_n0] 0x9002 0xf07f {:compresses jalr, :from [1], :fixed [[0 1] [2 0]]})
(insn c.add [rd_rs1_n0 c_rs2_n0] 0x9002 0xf003 {:compresses add, :from [0 2], :equal [0 1]}
  {:compresses add, :from [0 1], :equal [0 2]})
(insn c.swsp [c_rs2 c_uimm8sp_s] 0xc002 0xe003 {:compresses sw, :from [0 sp 2], :fixed [[1 2]]})
