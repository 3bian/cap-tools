(table rv_zfbfmin
  {:bases [rv32 rv64], :modules zfbfmin, :status ratified, :source [riscv-opcodes "a97ddb2"],
    :imports [rv_zfhmin::flh rv_zfhmin::fsh rv_zfhmin::fmv.x.h rv_zfhmin::fmv.h.x]})
(insn fcvt.bf16.s [fd fs1 rm] 0x44800053 0xfff0007f)
(insn fcvt.s.bf16 [fd fs1 rm] 0x40600053 0xfff0007f)
