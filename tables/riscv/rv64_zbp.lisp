(table rv64_zbp
  {:bases rv64, :modules zbp, :status unratified, :spec-version "a97ddb2",
    :source [riscv-opcodes "a97ddb2"]})
(alias grevi [rd rs1 shamtd] 0x68005013 0xfc00707f {:of rv64_zbb::rev8})
(alias gorci [rd rs1 shamtd] 0x28005013 0xfc00707f {:of rv_zbb::orc.b})
(alias shfli [rd rs1 shamtw] 0x08001013 0xfe00707f {:of rv32_zbkb::zip})
(alias unshfli [rd rs1 shamtw] 0x08005013 0xfe00707f {:of rv32_zbkb::unzip})
(insn xperm32 [rd rs1 rs2] 0x28000033 0xfe00707f)
