(table rv64_zba
  {:bases rv64, :modules zba, :status ratified, :source [riscv-opcodes "a97ddb2"]})
(insn add.uw [rd rs1 rs2] 0x0800003b 0xfe00707f)
(insn sh1add.uw [rd rs1 rs2] 0x2000203b 0xfe00707f)
(insn sh2add.uw [rd rs1 rs2] 0x2000403b 0xfe00707f)
(insn sh3add.uw [rd rs1 rs2] 0x2000603b 0xfe00707f)
(insn slli.uw [rd rs1 shamtd] 0x0800101b 0xfc00707f)
(alias zext.w [rd rs1] 0x0800003b 0xfff0707f {:of rv64_zba::add.uw})
