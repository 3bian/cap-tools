(table rv_zilx
  {:bases [rv32 rv64], :modules zilx, :status unratified, :spec-version "a97ddb2",
    :source [riscv-opcodes "a97ddb2"]})
(insn lxh [rd rs1 rs2] 0x9000102f 0xfe00707f)
(insn lxhu [rd rs1 rs2] 0x9000502f 0xfe00707f)
(insn lxw [rd rs1 rs2] 0x9000202f 0xfe00707f)
(insn lxsb [rd rs1 rs2] 0xd000002f 0xfe00707f)
(insn lxsbu [rd rs1 rs2] 0xd000402f 0xfe00707f)
(insn lxsh [rd rs1 rs2] 0xd000102f 0xfe00707f)
(insn lxshu [rd rs1 rs2] 0xd000502f 0xfe00707f)
(insn lxsw [rd rs1 rs2] 0xd000202f 0xfe00707f)
(alias lxb [rd rs1 rs2] 0xd000002f 0xfe00707f {:of rv_zilx::lxsb})
(alias lxbu [rd rs1 rs2] 0xd000402f 0xfe00707f {:of rv_zilx::lxsbu})
