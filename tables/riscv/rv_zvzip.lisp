(table rv_zvzip
  {:bases [rv32 rv64], :modules zvzip, :status unratified, :spec-version "a97ddb2",
    :source [riscv-opcodes "a97ddb2"]})
(insn vunzipe.v [vm vs2 vd] 0x4805a057 0xfc0ff07f)
(insn vunzipo.v [vm vs2 vd] 0x4807a057 0xfc0ff07f)
(insn vzip.vv [vm vs2 vs1 vd] 0xf8002057 0xfc00707f)
(insn vpaire.vv [vm vs2 vs1 vd] 0x3c000057 0xfc00707f)
(insn vpairo.vv [vm vs2 vs1 vd] 0x3c002057 0xfc00707f)
