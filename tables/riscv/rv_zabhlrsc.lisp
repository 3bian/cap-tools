(table rv_zabhlrsc
  {:bases [rv32 rv64], :modules zabhlrsc, :status unratified, :spec-version "a97ddb2",
    :source [riscv-opcodes "a97ddb2"]})
(insn lr.b [rd rs1 aq rl] 0x1000002f 0xf9f0707f)
(insn lr.h [rd rs1 aq rl] 0x1000102f 0xf9f0707f)
(insn sc.b [rd rs1 rs2 aq rl] 0x1800002f 0xf800707f)
(insn sc.h [rd rs1 rs2 aq rl] 0x1800102f 0xf800707f)
