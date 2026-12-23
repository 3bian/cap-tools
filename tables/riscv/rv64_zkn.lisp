(table rv64_zkn
  {:bases rv64, :modules zkn, :status ratified, :source [riscv-opcodes "a97ddb2"],
    :imports
    [rv64_zbb::rolw rv64_zbb::rorw rv64_zbb::roriw rv64_zbb::rori rv64_zbkb::packw
      rv64_zkne::aes64esm rv64_zkne::aes64es rv64_zknd::aes64ks1i rv64_zknd::aes64ks2
      rv64_zknd::aes64dsm rv64_zknd::aes64ds rv64_zknd::aes64im rv64_zknh::sha512sum0
      rv64_zknh::sha512sum1 rv64_zknh::sha512sig0 rv64_zknh::sha512sig1]})
(alias rev8 [rd rs1] 0x6b805013 0xfff0707f {:of rv64_zbb::rev8})
