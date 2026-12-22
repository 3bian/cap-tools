(table rv64_zkne {:bases rv64, :modules zkne, :status ratified, :source [riscv-opcodes "a97ddb2"], :imports [rv64_zknd::aes64ks1i rv64_zknd::aes64ks2]})
(insn aes64esm [rd rs1 rs2] #x36000033 #xfe00707f)
(insn aes64es [rd rs1 rs2] #x32000033 #xfe00707f)
