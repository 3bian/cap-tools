(table rv_zvbc
  {:bases [rv32 rv64], :modules zvbc, :status ratified, :source [riscv-opcodes "a97ddb2"]})
(insn vclmul.vv [vm vs2 vs1 vd] 0x30002057 0xfc00707f)
(insn vclmul.vx [vm vs2 rs1 vd] 0x30006057 0xfc00707f)
(insn vclmulh.vv [vm vs2 vs1 vd] 0x34002057 0xfc00707f)
(insn vclmulh.vx [vm vs2 rs1 vd] 0x34006057 0xfc00707f)
