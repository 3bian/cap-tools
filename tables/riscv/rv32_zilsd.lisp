(table rv32_zilsd
  {:bases rv32, :modules zilsd, :status ratified, :source [riscv-opcodes "a97ddb2"]})
(alias ld [rd_e rs1 imm12] 0x00003003 0x000070ff {:of rv64_i::ld})
(alias sd [imm12hi rs1 rs2_e imm12lo] 0x00003023 0x0010707f {:of rv64_i::sd})
