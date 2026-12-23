(table rv64_zkne
  {:bases rv64, :modules zkne, :status ratified, :source [riscv-opcodes "a97ddb2"],
    :imports [rv64_zknd::aes64ks1i rv64_zknd::aes64ks2]})
(insn aes64esm [rd rs1 rs2] 0x36000033 0xfe00707f)
(insn aes64es [rd rs1 rs2] 0x32000033 0xfe00707f)
