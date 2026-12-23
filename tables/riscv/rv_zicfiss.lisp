(table rv_zicfiss
  {:bases [rv32 rv64], :modules zicfiss, :status ratified, :source [riscv-opcodes "a97ddb2"]})
(insn ssamoswap.w [rd rs1 rs2 aq rl] 0x4800202f 0xf800707f)
(alias sspopchk.x1 [] 0xcdc0c073 0xffffffff {:of rv_zimop::mop.r.N})
(alias sspopchk.x5 [] 0xcdc2c073 0xffffffff {:of rv_zimop::mop.r.N})
(alias ssrdp [rd_n0] 0xcdc04073 0xfffff07f {:of rv_zimop::mop.r.N})
(alias sspush.x1 [] 0xce104073 0xffffffff {:of rv_zimop::mop.rr.N})
(alias sspush.x5 [] 0xce504073 0xffffffff {:of rv_zimop::mop.rr.N})
