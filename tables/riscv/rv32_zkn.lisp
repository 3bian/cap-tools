(table rv32_zkn
  {:bases rv32, :modules zkn, :status ratified, :source [riscv-opcodes "a97ddb2"],
    :imports
    [rv32_zkne::aes32esmi rv32_zkne::aes32esi rv32_zknd::aes32dsmi rv32_zknd::aes32dsi
      rv32_zknh::sha512sum0r rv32_zknh::sha512sum1r rv32_zknh::sha512sig0l
      rv32_zknh::sha512sig0h rv32_zknh::sha512sig1l rv32_zknh::sha512sig1h]})
(alias zip [rd rs1] 0x08f01013 0xfff0707f {:of rv32_zbkb::zip})
(alias unzip [rd rs1] 0x08f05013 0xfff0707f {:of rv32_zbkb::unzip})
(alias rori.rv32 [rd rs1 shamtw] 0x60005013 0xfe00707f {:of rv64_zbb::rori})
(alias rev8.rv32 [rd rs1] 0x69805013 0xfff0707f {:of rv32_zbkb::rev8.rv32})
