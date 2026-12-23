(table rv_zcb
  {:bases [rv32 rv64], :modules zcb, :status ratified, :source [riscv-opcodes "a97ddb2"]})
(insn c.lbu [rd_p rs1_p c_uimm2] 0x8000 0xfc03 {:compresses lbu, :from [0 1 2]})
(insn c.lhu [rd_p rs1_p c_uimm1] 0x8400 0xfc43 {:compresses lhu, :from [0 1 2]})
(insn c.lh [rd_p rs1_p c_uimm1] 0x8440 0xfc43 {:compresses lh, :from [0 1 2]})
(insn c.sb [rs2_p rs1_p c_uimm2] 0x8800 0xfc03 {:compresses sb, :from [0 1 2]})
(insn c.sh [rs2_p rs1_p c_uimm1] 0x8c00 0xfc43 {:compresses sh, :from [0 1 2]})
(insn c.zext.b [rd_rs1_p] 0x9c61 0xfc7f
  {:compresses andi, :from [0], :equal [0 1], :fixed [[2 255]]})
(insn c.sext.b [rd_rs1_p] 0x9c65 0xfc7f {:compresses sext.b, :from [0], :equal [0 1]})
(insn c.zext.h [rd_rs1_p] 0x9c69 0xfc7f {:compresses zext.h, :from [0], :equal [0 1]}
  {:compresses packw, :from [0], :equal [0 1], :fixed [[2 0]]})
(insn c.sext.h [rd_rs1_p] 0x9c6d 0xfc7f {:compresses sext.h, :from [0], :equal [0 1]})
(insn c.not [rd_rs1_p] 0x9c75 0xfc7f
  {:compresses xori, :from [0], :equal [0 1], :fixed [[2 -1]]})
(insn c.mul [rd_rs1_p rs2_p] 0x9c41 0xfc63 {:compresses mul, :from [0 2], :equal [0 1]}
  {:compresses mul, :from [0 1], :equal [0 2]})
