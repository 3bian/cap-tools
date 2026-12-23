(table rv_zvtbase
  {:bases [rv32 rv64], :modules zvtbase, :status unratified, :spec-version "a97ddb2",
    :source [riscv-opcodes "a97ddb2"]})
(insn msetmtype [rs2 rs1] 0x84007057 0xfe007fff)
(insn msettn [rs1 rd] 0x88007057 0xfff0707f)
(insn msettm [rs1 rd] 0x88107057 0xfff0707f)
(insn msettk [rs1 rd] 0x88207057 0xfff0707f)
(insn msetmtypei [zvt_altfmt zvt_vsew zvt_mtwiden] 0x88407057 0xee7e7fff)
(insn vtle32 [rs2 rs1] 0x52007007 0xfe007fff)
(insn vtse32 [rs2 rs1] 0x52007027 0xfe007fff)
(insn vtmv.v.t [rs1 vd] 0x43f06057 0xfff0707f)
(insn vtmv.t.v [vs2 rs1] 0x5e006057 0xfe007fff)
(insn vtzero [zvt_mtd16] 0x43e06057 0xfffff0ff)
(insn vtdiscard [] 0x43c06057 0xffffffff)
