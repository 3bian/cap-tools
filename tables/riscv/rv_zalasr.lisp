(table rv_zalasr
  {:bases [rv32 rv64], :modules zalasr, :status ratified, :source [riscv-opcodes "a97ddb2"]})
(insn lb.aq [rd rs1 rl] 0x3400002f 0xfdf0707f)
(insn lh.aq [rd rs1 rl] 0x3400102f 0xfdf0707f)
(insn lw.aq [rd rs1 rl] 0x3400202f 0xfdf0707f)
(insn sb.rl [rs1 rs2 aq] 0x3a00002f 0xfa007fff)
(insn sh.rl [rs1 rs2 aq] 0x3a00102f 0xfa007fff)
(insn sw.rl [rs1 rs2 aq] 0x3a00202f 0xfa007fff)
