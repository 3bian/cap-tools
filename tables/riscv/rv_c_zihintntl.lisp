(table rv_c_zihintntl
  {:bases [rv32 rv64], :modules [c zihintntl], :status ratified,
    :source [riscv-opcodes "a97ddb2"]})
(alias c.ntl.p1 [] 0x900a 0xffff {:of rv_c::c.add})
(alias c.ntl.pall [] 0x900e 0xffff {:of rv_c::c.add})
(alias c.ntl.s1 [] 0x9012 0xffff {:of rv_c::c.add})
(alias c.ntl.all [] 0x9016 0xffff {:of rv_c::c.add})
