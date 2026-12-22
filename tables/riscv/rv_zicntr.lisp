(table rv_zicntr {:bases [rv32 rv64], :modules zicntr, :status ratified, :source [riscv-opcodes "a97ddb2"]})
(alias rdcycle [rd] #xc0002073 #xfffff07f {:of rv_zicsr::csrrs})
(alias rdtime [rd] #xc0102073 #xfffff07f {:of rv_zicsr::csrrs})
(alias rdinstret [rd] #xc0202073 #xfffff07f {:of rv_zicsr::csrrs})
