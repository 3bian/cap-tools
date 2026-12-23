(table rv_zifencei
  {:bases [rv32 rv64], :modules zifencei, :status ratified, :source [riscv-opcodes "a97ddb2"]})
(insn fence.i [imm12 rs1 rd] 0x0000100f 0x0000707f)
