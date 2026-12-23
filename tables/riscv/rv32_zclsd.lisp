(table rv32_zclsd
  {:bases rv32, :modules zclsd, :status ratified, :source [riscv-opcodes "a97ddb2"]})
(alias c.ld [fd_p_e rs1_p c_uimm8lo c_uimm8hi] 0x6000 0xe007 {:of rv32_c_f::c.flw})
(alias c.sd [rs1_p fs2_p_e c_uimm8hi c_uimm8lo] 0xe000 0xe007 {:of rv32_c_f::c.fsw})
(alias c.ldsp [rd_n0_e c_uimm9sphi c_uimm9splo] 0x6002 0xe083 {:of rv32_c_f::c.flwsp})
(alias c.sdsp [c_fs2_e c_uimm9sp_s] 0xe002 0xe007 {:of rv32_c_f::c.fswsp})
