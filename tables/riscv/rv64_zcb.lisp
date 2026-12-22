(table rv64_zcb {:bases rv64, :modules zcb, :status ratified, :source [riscv-opcodes "a97ddb2"]})
(insn c.zext.w [rd_rs1_p] #x9c71 #xfc7f {:compresses add.uw, :from [0], :equal [0 1], :fixed [[2 0]]})
(alias c.sext.w [rd_rs1_n0] #x2001 #xf07f {:of rv64_c::c.addiw})
