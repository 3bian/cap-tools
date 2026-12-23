;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(table rvy
  {:bases rv64y, :modules y, :status draft, :spec-version "0.9.10-draft",
    :source [cva6-cheri "c1eda9b"]})
(insn yadd [cd cs1 rs2_n0] 0x0600007b 0xfe00707f)
(insn ymv [cd cs1] 0x0600007b 0xfff0707f)
(insn yaddrw [cd cs1 rs2] 0x1600007b 0xfe00707f)
(insn ypermc [cd cs1 rs2] 0x2600007b 0xfe00707f)
(insn yhiw [cd rs1 rs2] 0x0200007b 0xfe00707f)
(insn ybndsw [cd cs1 rs2] 0x3600007b 0xfe00707f)
(insn ybndsrw [cd cs1 rs2] 0x4600007b 0xfe00707f)
(insn yeq [rd cs1 cs2] 0x0c00007b 0xfe00707f)
(insn yss [rd cs1 cs2] 0x1c00007b 0xfe00707f)
(insn yunseals [cd cs1 cs2] 0x0e00007b 0xfe00707f)
(insn ybld [cd cs1 cs2] 0x1e00007b 0xfe00707f)
(insn yseale [cd cs2] 0x2e00007b 0xfe0ff07f)
(insn ymodew [cd_n0 cs1 rs2] 0x5600007b 0xfe00707f {:requires zyhybrid})
(insn ymodeswy [] 0x5600007b 0xffffffff {:requires zyhybrid})
(insn ymodeswi [] 0x5610007b 0xffffffff {:requires zyhybrid})
(insn ybndsrdw [cd cs1 rs2] 0x6600007b 0xfe00707f)
(insn ybaser [rd cs1] 0xf400007b 0xfff0707f)
(insn ypermr [rd cs1] 0xf410007b 0xfff0707f)
(insn ytopr [rd cs1] 0xf420007b 0xfff0707f)
(insn ylenr [rd cs1] 0xf430007b 0xfff0707f)
(insn ytagr [rd cs1] 0xf440007b 0xfff0707f)
(insn ytyper [rd cs1] 0xf450007b 0xfff0707f)
(insn yamask [rd rs1] 0xf000007b 0xfff0707f)
(insn ymoder [rd cs1] 0xf460007b 0xfff0707f {:requires zyhybrid})
(insn yhir [rd cs1] 0xf470007b 0xfff0707f)
(insn ly [cd cs1_n0 imm12] 0x0000107b 0x0000707f)
(insn sy [imm12hi cs1_n0 cs2 imm12lo] 0x0000207b 0x0000707f)
(insn yaddi [cd cs1 imm12] 0x0000407b 0x0000707f)
(insn ybndswi [cd cs1 uimm9] 0xe000507b 0xe000707f)
(insn lr.y [cd cs1_n0 aq rl] 0x1000307b 0xf9f0707f {:requires zalrsc})
(insn sc.y [rd cs1_n0 cs2 aq rl] 0x1800307b 0xf800707f {:requires zalrsc})
(insn amoswap.y [cd cs1_n0 cs2 aq rl] 0x0800307b 0xf800707f {:requires zaamo})
(insn ysh1add [cd rs1 cs2] 0x0a00007b 0xfe00707f {:requires zba})
(insn ysh2add [cd rs1 cs2] 0x1a00007b 0xfe00707f {:requires zba})
(insn ysh3add [cd rs1 cs2] 0x2a00007b 0xfe00707f {:requires zba})
(insn ysh4add [cd rs1 cs2] 0x3a00007b 0xfe00707f {:requires zba})
(table rvy_zcy
  {:bases rv64y, :modules zcy, :status draft, :spec-version "0.9.10-draft",
    :source [cva6-cheri "c1eda9b"]})
(insn c.ly [cd_p cs1_p c_uimm9lo c_uimm9hi] 0x2000 0xe003 {:slot c.fld}
  {:compresses ly, :from [0 1 2]})
(insn c.sy [cs1_p cs2_p c_uimm9lo c_uimm9hi] 0xa000 0xe003 {:slot c.fsd}
  {:compresses sy, :from [0 1 2]})
(insn c.lysp [cd_n0 c_uimm10sphi c_uimm10splo] 0x2002 0xe003 {:slot c.fldsp}
  {:compresses ly, :from [0 sp 2], :fixed [[1 2]]})
(insn c.sysp [c_cs2 c_uimm10sp_s] 0xa002 0xe003 {:slot c.fsdsp}
  {:compresses sy, :from [0 sp 2], :fixed [[1 2]]})
(modified rvy [auipc jal jalr c.jal c.jr c.jalr c.mv c.addi16sp c.addi4spn
    mret sret dret csrrw csrrs csrrc csrrwi csrrsi csrrci
    cbo.inval cbo.clean cbo.flush cbo.zero prefetch.i prefetch.r prefetch.w
    cm.push cm.pop cm.popret cm.popretz cm.mvsa01 cm.mva01s cm.jalt cm.jt])
