(table rv_c_zicfiss
  {:bases [rv32 rv64], :modules [c zicfiss], :status ratified,
    :source [riscv-opcodes "a97ddb2"]})
(alias c.sspush.x1 [] 0x6081 0xffff {:of rv_zcmop::c.mop.N})
(alias c.sspopchk.x5 [] 0x6281 0xffff {:of rv_zcmop::c.mop.N})
