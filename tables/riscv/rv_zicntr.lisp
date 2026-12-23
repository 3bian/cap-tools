(table rv_zicntr
  {:bases [rv32 rv64], :modules zicntr, :status ratified, :source [riscv-opcodes "a97ddb2"]})
(alias rdcycle [rd] 0xc0002073 0xfffff07f {:of rv_zicsr::csrrs})
(alias rdtime [rd] 0xc0102073 0xfffff07f {:of rv_zicsr::csrrs})
(alias rdinstret [rd] 0xc0202073 0xfffff07f {:of rv_zicsr::csrrs})
