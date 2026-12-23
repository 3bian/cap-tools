(table rv_system
  {:bases [rv32 rv64], :modules system, :status ratified, :source [riscv-opcodes "a97ddb2"]})
(insn mret [] 0x30200073 0xffffffff)
(insn wfi [] 0x10500073 0xffffffff)
