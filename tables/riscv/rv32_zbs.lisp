(table rv32_zbs
  {:bases rv32, :modules zbs, :status ratified, :source [riscv-opcodes "a97ddb2"]})
(alias bclri.rv32 [rd rs1 shamtw] 0x48001013 0xfe00707f {:of rv64_zbs::bclri})
(alias bexti.rv32 [rd rs1 shamtw] 0x48005013 0xfe00707f {:of rv64_zbs::bexti})
(alias binvi.rv32 [rd rs1 shamtw] 0x68001013 0xfe00707f {:of rv64_zbs::binvi})
(alias bseti.rv32 [rd rs1 shamtw] 0x28001013 0xfe00707f {:of rv64_zbs::bseti})
