(table rv64_zilx
  {:bases rv64, :modules zilx, :status unratified, :spec-version "a97ddb2",
    :source [riscv-opcodes "a97ddb2"]})
(insn lxwu [rd rs1 rs2] 0x9000602f 0xfe00707f)
(insn lxd [rd rs1 rs2] 0x9000302f 0xfe00707f)
(insn lxswu [rd rs1 rs2] 0xd000602f 0xfe00707f)
(insn lxsd [rd rs1 rs2] 0xd000302f 0xfe00707f)
(insn lxsuwb [rd rs1 rs2] 0xf000002f 0xfe00707f)
(insn lxsuwbu [rd rs1 rs2] 0xf000402f 0xfe00707f)
(insn lxsuwh [rd rs1 rs2] 0xf000102f 0xfe00707f)
(insn lxsuwhu [rd rs1 rs2] 0xf000502f 0xfe00707f)
(insn lxsuww [rd rs1 rs2] 0xf000202f 0xfe00707f)
(insn lxsuwwu [rd rs1 rs2] 0xf000602f 0xfe00707f)
(insn lxsuwd [rd rs1 rs2] 0xf000302f 0xfe00707f)
