(table rv32_zbkb
  {:bases rv32, :modules zbkb, :status ratified, :source [riscv-opcodes "a97ddb2"]})
(insn zip [rd rs1] 0x08f01013 0xfff0707f)
(insn unzip [rd rs1] 0x08f05013 0xfff0707f)
(alias rori.rv32 [rd rs1 shamtw] 0x60005013 0xfe00707f {:of rv64_zbb::rori})
(insn rev8.rv32 [rd rs1] 0x69805013 0xfff0707f)
