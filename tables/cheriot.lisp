;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(table xcheriot
  {:bases rv32e, :modules xcheriot, :status frozen, :source [cheriot-sail "f635218"]})
(insn cgetperm [rd cs1] 0xfe00005b 0xfff0707f)
(insn cgettype [rd cs1] 0xfe10005b 0xfff0707f)
(insn cgetbase [rd cs1] 0xfe20005b 0xfff0707f)
(insn cgetlen [rd cs1] 0xfe30005b 0xfff0707f)
(insn cgettag [rd cs1] 0xfe40005b 0xfff0707f)
(insn cgetaddr [rd cs1] 0xfef0005b 0xfff0707f)
(insn cgethigh [rd cs1] 0xff70005b 0xfff0707f)
(insn cgettop [rd cs1] 0xff80005b 0xfff0707f)
(insn cmove [cd cs1] 0xfea0005b 0xfff0707f)
(insn ccleartag [cd cs1] 0xfeb0005b 0xfff0707f)
(insn crrl [rd rs1] 0xfe80005b 0xfff0707f)
(insn cram [rd rs1] 0xfe90005b 0xfff0707f)
(insn cspecialrw [cd scr cs1] 0x0200005b 0xfe00707f)
(insn csetbounds [cd cs1 rs2] 0x1000005b 0xfe00707f)
(insn csetboundsexact [cd cs1 rs2] 0x1200005b 0xfe00707f)
(insn csetboundsrounddown [cd cs1 rs2] 0x1400005b 0xfe00707f)
(insn cseal [cd cs1 cs2] 0x1600005b 0xfe00707f)
(insn cunseal [cd cs1 cs2] 0x1800005b 0xfe00707f)
(insn candperm [cd cs1 rs2] 0x1a00005b 0xfe00707f)
(insn csetaddr [cd cs1 rs2] 0x2000005b 0xfe00707f)
(insn cincaddr [cd cs1 rs2] 0x2200005b 0xfe00707f)
(insn csub [rd cs1 cs2] 0x2800005b 0xfe00707f)
(insn csethigh [cd cs1 rs2] 0x2c00005b 0xfe00707f)
(insn ctestsubset [rd cs1 cs2] 0x4000005b 0xfe00707f)
(insn cseqx [rd cs1 cs2] 0x4200005b 0xfe00707f)
(insn cincaddrimm [cd cs1 imm12] 0x0000105b 0x0000707f)
(insn csetboundsimm [cd cs1 imm12] 0x0000205b 0x0000707f)
(insn auicgp [cd imm20] 0x0000007b 0x0000007f)
(insn auipcc [cd imm20] 0x00000017 0x0000007f {:slot auipc})
(insn cjal [cd jimm20] 0x0000006f 0x0000007f {:slot jal})
(insn cjalr [cd cs1 imm12] 0x00000067 0x0000707f {:slot jalr})
(insn lc [cd cs1 imm12] 0x00003003 0x0000707f {:slot ld})
(insn sc [imm12hi cs1 cs2 imm12lo] 0x00003023 0x0000707f {:slot sd})
(insn clr.c [cd cs1 aq rl] 0x1000302f 0xf9f0707f {:slot lr.d, :requires zalrsc})
(insn csc.c [rd cs1 cs2 aq rl] 0x1800302f 0xf800707f {:slot sc.d, :requires zalrsc})
(insn camoswap.c [cd cs1 cs2 aq rl] 0x0800302f 0xf800707f {:slot amoswap.d, :requires zaamo})
(insn c.clc [cd_p cs1_p c_uimm8lo c_uimm8hi] 0x6000 0xe003 {:slot c.flw}
  {:compresses lc, :from [0 1 2]})
(insn c.csc [cs1_p cs2_p c_uimm8lo c_uimm8hi] 0xe000 0xe003 {:slot c.fsw}
  {:compresses sc, :from [0 1 2]})
(insn c.clcsp [cd_n0 c_uimm9sphi c_uimm9splo] 0x6002 0xe003 {:slot c.flwsp}
  {:compresses lc, :from [0 sp 2], :fixed [[1 2]]})
(insn c.cscsp [c_cs2 c_uimm9sp_s] 0xe002 0xe003 {:slot c.fswsp}
  {:compresses sc, :from [0 sp 2], :fixed [[1 2]]})
(insn c.cincaddr16csp [c_nzimm10hi c_nzimm10lo] 0x6101 0xef83 {:slot c.addi16sp}
  {:compresses cincaddrimm, :from [sp 2], :fixed [[0 2] [1 2]]})
(insn c.cincaddr4cspn [cd_p c_nzuimm10] 0x0000 0xe003 {:slot c.addi4spn}
  {:compresses cincaddrimm, :from [0 sp 2], :fixed [[1 2]]})
(insn c.cjal [c_imm12] 0x2001 0xe003 {:slot c.jal}
  {:compresses cjal, :from [1], :fixed [[0 1]]})
(insn c.cjr [c_cs1_n0] 0x8002 0xf07f {:slot c.jr}
  {:compresses cjalr, :from [1], :fixed [[0 0] [2 0]]})
(insn c.cjalr [c_cs1_n0] 0x9002 0xf07f {:slot c.jalr}
  {:compresses cjalr, :from [1], :fixed [[0 1] [2 0]]})
(scr cspecialrw {mtcc 28, mtdc 29, mscratchc 30, mepcc 31})
