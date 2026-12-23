(table rv_zcmp
  {:bases [rv32 rv64], :modules zcmp, :status ratified, :source [riscv-opcodes "a97ddb2"]})
(insn cm.push [c_rlist c_spimm] 0xb802 0xff03)
(insn cm.pop [c_rlist c_spimm] 0xba02 0xff03)
(insn cm.popretz [c_rlist c_spimm] 0xbc02 0xff03)
(insn cm.popret [c_rlist c_spimm] 0xbe02 0xff03)
(insn cm.mvsa01 [c_sreg1 c_sreg2] 0xac22 0xfc63)
(insn cm.mva01s [c_sreg1 c_sreg2] 0xac62 0xfc63)
