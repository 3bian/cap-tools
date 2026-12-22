(table rv32_zicntr {:bases rv32, :modules zicntr, :status ratified, :source [riscv-opcodes "a97ddb2"]})
(alias rdcycleh [rd] #xc8002073 #xfffff07f {:of rv_zicsr::csrrs})
(alias rdtimeh [rd] #xc8102073 #xfffff07f {:of rv_zicsr::csrrs})
(alias rdinstreth [rd] #xc8202073 #xfffff07f {:of rv_zicsr::csrrs})
