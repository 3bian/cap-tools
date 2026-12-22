(table rv32_zbb {:bases rv32, :modules zbb, :status ratified, :source [riscv-opcodes "a97ddb2"]})
(alias zext.h.rv32 [rd rs1] #x08004033 #xfff0707f {:of rv_zbkb::pack})
(alias rev8.rv32 [rd rs1] #x69805013 #xfff0707f {:of rv32_zbkb::rev8.rv32})
(alias rori.rv32 [rd rs1 shamtw] #x60005013 #xfe00707f {:of rv64_zbb::rori})
