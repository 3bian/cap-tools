(table rv32_zicntr
  {:bases rv32, :modules zicntr, :status ratified, :source [riscv-opcodes "a97ddb2"]})
(alias rdcycleh [rd] 0xc8002073 0xfffff07f {:of rv_zicsr::csrrs})
(alias rdtimeh [rd] 0xc8102073 0xfffff07f {:of rv_zicsr::csrrs})
(alias rdinstreth [rd] 0xc8202073 0xfffff07f {:of rv_zicsr::csrrs})
