(table rv64_zks
  {:bases rv64, :modules zks, :status ratified, :source [riscv-opcodes "a97ddb2"],
    :imports [rv64_zbb::rolw rv64_zbb::rorw rv64_zbb::roriw rv64_zbb::rori rv64_zbkb::packw]})
(alias rev8 [rd rs1] 0x6b805013 0xfff0707f {:of rv64_zbb::rev8})
