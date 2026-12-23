(table rv64_zbkb
  {:bases rv64, :modules zbkb, :status ratified, :source [riscv-opcodes "a97ddb2"],
    :imports [rv64_zbb::rolw rv64_zbb::rorw rv64_zbb::roriw rv64_zbb::rori]})
(alias rev8 [rd rs1] 0x6b805013 0xfff0707f {:of rv64_zbb::rev8})
(insn packw [rd rs1 rs2] 0x0800403b 0xfe00707f)
