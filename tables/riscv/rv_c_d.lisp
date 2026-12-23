(table rv_c_d
  {:bases [rv32 rv64], :modules [c d], :status ratified, :source [riscv-opcodes "a97ddb2"]})
(insn c.fld [fd_p rs1_p c_uimm8lo c_uimm8hi] 0x2000 0xe003 {:compresses fld, :from [0 1 2]})
(insn c.fsd [rs1_p fs2_p c_uimm8lo c_uimm8hi] 0xa000 0xe003 {:compresses fsd, :from [0 1 2]})
(insn c.fldsp [fd c_uimm9sphi c_uimm9splo] 0x2002 0xe003
  {:compresses fld, :from [0 sp 2], :fixed [[1 2]]})
(insn c.fsdsp [c_fs2 c_uimm9sp_s] 0xa002 0xe003
  {:compresses fsd, :from [0 sp 2], :fixed [[1 2]]})
