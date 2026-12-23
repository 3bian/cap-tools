(table rv_zicfilp
  {:bases [rv32 rv64], :modules zicfilp, :status ratified, :source [riscv-opcodes "a97ddb2"]})
(alias lpad [imm20] 0x00000017 0x00000fff {:of rv_i::auipc})
