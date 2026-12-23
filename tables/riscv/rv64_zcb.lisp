(table rv64_zcb
  {:bases rv64, :modules zcb, :status ratified, :source [riscv-opcodes "a97ddb2"]})
(insn c.zext.w [rd_rs1_p] 0x9c71 0xfc7f
  {:compresses add.uw, :from [0], :equal [0 1], :fixed [[2 0]]})
(alias c.sext.w [rd_rs1_n0] 0x2001 0xf07f {:of rv64_c::c.addiw})
