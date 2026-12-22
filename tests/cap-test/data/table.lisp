;; Sample rows, in the Annex O format.
(table rv_i {:bases [rv32 rv64], :modules i, :status ratified})
(insn addi [rd rs1 imm12] #x00000013 #x0000707f)
(table rv_c {:bases [rv32 rv64], :modules c, :status ratified})
(insn c.addi [rd c_nzimm6] #x0001 #xe003)
(alias c.jt [c_index_jt] #xa002 #xfc03 {:of rv_zcmt::cm.jt})
(table rv_f {:bases [rv32 rv64], :modules f, :status ratified})
(insn beq [bimm12hi rs1 rs2 bimm12lo] #x00000063 #x0000707f)
(insn fsqrt.s [fd rs1 rm] #x58000053 #x0000007f)
