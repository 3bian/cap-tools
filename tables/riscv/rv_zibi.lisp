(table rv_zibi
  {:bases [rv32 rv64], :modules zibi, :status unratified, :spec-version "a97ddb2",
    :source [riscv-opcodes "a97ddb2"]})
(insn beqi [imm12hi imm5 rs1 imm12lo] 0x00002063 0x0000707f)
(insn bnei [imm12hi imm5 rs1 imm12lo] 0x00003063 0x0000707f)
