(table rv_zvabd
  {:bases [rv32 rv64], :modules zvabd, :status unratified, :spec-version "a97ddb2",
    :source [riscv-opcodes "a97ddb2"]})
(insn vabd.vv [vm vs2 vs1 vd] 0x54002057 0xfc00707f)
(insn vabd.vx [vm vs2 rs1 vd] 0x54006057 0xfc00707f)
(insn vabdu.vv [vm vs2 vs1 vd] 0x58002057 0xfc00707f)
(insn vabdu.vx [vm vs2 rs1 vd] 0x58006057 0xfc00707f)
(insn vwabda.vv [vm vs2 vs1 vd] 0xf4000057 0xfc00707f)
(insn vwabda.vx [vm vs2 rs1 vd] 0xf4004057 0xfc00707f)
(insn vwabdau.vv [vm vs2 vs1 vd] 0xf8000057 0xfc00707f)
(insn vwabdau.vx [vm vs2 rs1 vd] 0xf8004057 0xfc00707f)
