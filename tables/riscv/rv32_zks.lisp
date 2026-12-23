(table rv32_zks
  {:bases rv32, :modules zks, :status ratified, :source [riscv-opcodes "a97ddb2"]})
(alias zip [rd rs1] 0x08f01013 0xfff0707f {:of rv32_zbkb::zip})
(alias unzip [rd rs1] 0x08f05013 0xfff0707f {:of rv32_zbkb::unzip})
(alias rori.rv32 [rd rs1 shamtw] 0x60005013 0xfe00707f {:of rv64_zbb::rori})
(alias rev8.rv32 [rd rs1] 0x69805013 0xfff0707f {:of rv32_zbkb::rev8.rv32})
