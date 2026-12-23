;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(semantics rv64_imc {:source [sail-riscv "23337e32c831e3cb569f5c3ffd7e3bfea1c62524"], :xlen 64})

(sem addi  [rd rs1 imm]   (set rd (add64 (reg rs1) imm)))
(sem addiw [rd rs1 imm]   (set rd (sext32 (add32 (reg rs1) imm))))
(sem slti  [rd rs1 imm]   (set rd (slt (reg rs1) imm)))
(sem sltiu [rd rs1 imm]   (set rd (sltu (reg rs1) imm)))
(sem xori  [rd rs1 imm]   (set rd (xor64 (reg rs1) imm)))
(sem ori   [rd rs1 imm]   (set rd (or64 (reg rs1) imm)))
(sem andi  [rd rs1 imm]   (set rd (and64 (reg rs1) imm)))
(sem slli  [rd rs1 shamt] (set rd (sll64 (reg rs1) shamt)))
(sem srli  [rd rs1 shamt] (set rd (srl64 (reg rs1) shamt)))
(sem srai  [rd rs1 shamt] (set rd (sra64 (reg rs1) shamt)))
(sem slliw [rd rs1 shamt] (set rd (sext32 (sll32 (reg rs1) shamt))))
(sem srliw [rd rs1 shamt] (set rd (sext32 (srl32 (reg rs1) shamt))))
(sem sraiw [rd rs1 shamt] (set rd (sext32 (sra32 (reg rs1) shamt))))
(sem lui   [rd imm]       (set rd imm))
(sem auipc [rd imm]       (set rd (add64 pc imm)))

(sem add   [rd rs1 rs2]   (set rd (add64 (reg rs1) (reg rs2))))
(sem sub   [rd rs1 rs2]   (set rd (sub64 (reg rs1) (reg rs2))))
(sem sll   [rd rs1 rs2]   (set rd (sll64 (reg rs1) (and64 (reg rs2) 0x3f))))
(sem slt   [rd rs1 rs2]   (set rd (slt (reg rs1) (reg rs2))))
(sem sltu  [rd rs1 rs2]   (set rd (sltu (reg rs1) (reg rs2))))
(sem xor   [rd rs1 rs2]   (set rd (xor64 (reg rs1) (reg rs2))))
(sem srl   [rd rs1 rs2]   (set rd (srl64 (reg rs1) (and64 (reg rs2) 0x3f))))
(sem sra   [rd rs1 rs2]   (set rd (sra64 (reg rs1) (and64 (reg rs2) 0x3f))))
(sem or    [rd rs1 rs2]   (set rd (or64 (reg rs1) (reg rs2))))
(sem and   [rd rs1 rs2]   (set rd (and64 (reg rs1) (reg rs2))))
(sem addw  [rd rs1 rs2]   (set rd (sext32 (add32 (reg rs1) (reg rs2)))))
(sem subw  [rd rs1 rs2]   (set rd (sext32 (sub32 (reg rs1) (reg rs2)))))
(sem sllw  [rd rs1 rs2]   (set rd (sext32 (sll32 (reg rs1) (and64 (reg rs2) 0x1f)))))
(sem srlw  [rd rs1 rs2]   (set rd (sext32 (srl32 (reg rs1) (and64 (reg rs2) 0x1f)))))
(sem sraw  [rd rs1 rs2]   (set rd (sext32 (sra32 (reg rs1) (and64 (reg rs2) 0x1f)))))

(sem mul    [rd rs1 rs2]  (set rd (mul64 (reg rs1) (reg rs2))))
(sem mulh   [rd rs1 rs2]  (set rd (mulh64 (reg rs1) (reg rs2))))
(sem mulhsu [rd rs1 rs2]  (set rd (mulhsu64 (reg rs1) (reg rs2))))
(sem mulhu  [rd rs1 rs2]  (set rd (mulhu64 (reg rs1) (reg rs2))))
(sem div    [rd rs1 rs2]  (set rd (div64s (reg rs1) (reg rs2))))
(sem divu   [rd rs1 rs2]  (set rd (div64u (reg rs1) (reg rs2))))
(sem rem    [rd rs1 rs2]  (set rd (rem64s (reg rs1) (reg rs2))))
(sem remu   [rd rs1 rs2]  (set rd (rem64u (reg rs1) (reg rs2))))
(sem mulw   [rd rs1 rs2]  (set rd (sext32 (mul32 (reg rs1) (reg rs2)))))
(sem divw   [rd rs1 rs2]  (set rd (sext32 (div32s (reg rs1) (reg rs2)))))
(sem divuw  [rd rs1 rs2]  (set rd (sext32 (div32u (reg rs1) (reg rs2)))))
(sem remw   [rd rs1 rs2]  (set rd (sext32 (rem32s (reg rs1) (reg rs2)))))
(sem remuw  [rd rs1 rs2]  (set rd (sext32 (rem32u (reg rs1) (reg rs2)))))

(sem beq  [rs1 rs2 imm]   (when (eq64 (reg rs1) (reg rs2))  (set-pc (add64 pc imm))))
(sem bne  [rs1 rs2 imm]   (when (ne64 (reg rs1) (reg rs2))  (set-pc (add64 pc imm))))
(sem blt  [rs1 rs2 imm]   (when (lt64s (reg rs1) (reg rs2)) (set-pc (add64 pc imm))))
(sem bge  [rs1 rs2 imm]   (when (ge64s (reg rs1) (reg rs2)) (set-pc (add64 pc imm))))
(sem bltu [rs1 rs2 imm]   (when (lt64u (reg rs1) (reg rs2)) (set-pc (add64 pc imm))))
(sem bgeu [rs1 rs2 imm]   (when (ge64u (reg rs1) (reg rs2)) (set-pc (add64 pc imm))))

(sem jal  [rd imm]        (seq (set rd (add64 pc 4)) (set-pc (add64 pc imm))))
(sem jalr [rd rs1 imm]
  (let [target (and64 (add64 (reg rs1) imm) 0xfffffffffffffffeN)]
    (seq (set rd (add64 pc 4)) (set-pc target))))

(sem lb  [rd rs1 imm]     (set rd (sext8 (load8 (add64 (reg rs1) imm)))))
(sem lh  [rd rs1 imm]     (set rd (sext16 (load16 (add64 (reg rs1) imm)))))
(sem lw  [rd rs1 imm]     (set rd (sext32 (load32 (add64 (reg rs1) imm)))))
(sem ld  [rd rs1 imm]     (set rd (load64 (add64 (reg rs1) imm))))
(sem lbu [rd rs1 imm]     (set rd (zext8 (load8 (add64 (reg rs1) imm)))))
(sem lhu [rd rs1 imm]     (set rd (zext16 (load16 (add64 (reg rs1) imm)))))
(sem lwu [rd rs1 imm]     (set rd (zext32 (load32 (add64 (reg rs1) imm)))))
(sem sb  [rs1 rs2 imm]    (store8 (add64 (reg rs1) imm) (reg rs2)))
(sem sh  [rs1 rs2 imm]    (store16 (add64 (reg rs1) imm) (reg rs2)))
(sem sw  [rs1 rs2 imm]    (store32 (add64 (reg rs1) imm) (reg rs2)))
(sem sd  [rs1 rs2 imm]    (store64 (add64 (reg rs1) imm) (reg rs2)))

(sem fence  [fm pred succ rs1 rd] (fence fm pred succ))
(sem ecall  []                    (trap :ecall))
(sem ebreak []                    (trap :ebreak))

(sem c.addi4spn [rd imm]      (set rd (add64 (reg x2) imm)))
(sem c.lw       [rd rs1 imm]  (set rd (sext32 (load32 (add64 (reg rs1) imm)))))
(sem c.sw       [rs1 rs2 imm] (store32 (add64 (reg rs1) imm) (reg rs2)))
(sem c.nop      []            (nop))
(sem c.addi     [rd imm]      (set rd (add64 (reg rd) imm)))
(sem c.li       [rd imm]      (set rd imm))
(sem c.addi16sp [imm]         (set x2 (add64 (reg x2) imm)))
(sem c.lui      [rd imm]      (set rd imm))
(sem c.andi     [rd imm]      (set rd (and64 (reg rd) imm)))
(sem c.sub      [rd rs2]      (set rd (sub64 (reg rd) (reg rs2))))
(sem c.xor      [rd rs2]      (set rd (xor64 (reg rd) (reg rs2))))
(sem c.or       [rd rs2]      (set rd (or64 (reg rd) (reg rs2))))
(sem c.and      [rd rs2]      (set rd (and64 (reg rd) (reg rs2))))
(sem c.j        [imm]         (set-pc (add64 pc imm)))
(sem c.beqz     [rs1 imm]     (when (eq64 (reg rs1) 0) (set-pc (add64 pc imm))))
(sem c.bnez     [rs1 imm]     (when (ne64 (reg rs1) 0) (set-pc (add64 pc imm))))
(sem c.lwsp     [rd imm]      (set rd (sext32 (load32 (add64 (reg x2) imm)))))
(sem c.jr       [rs1]         (set-pc (and64 (reg rs1) 0xfffffffffffffffeN)))
(sem c.mv       [rd rs2]      (set rd (reg rs2)))
(sem c.ebreak   []            (trap :ebreak))
(sem c.jalr     [rs1]
  (let [target (and64 (reg rs1) 0xfffffffffffffffeN)]
    (seq (set x1 (add64 pc 2)) (set-pc target))))
(sem c.add      [rd rs2]      (set rd (add64 (reg rd) (reg rs2))))
(sem c.swsp     [rs2 imm]     (store32 (add64 (reg x2) imm) (reg rs2)))
(sem c.ld       [rd rs1 imm]  (set rd (load64 (add64 (reg rs1) imm))))
(sem c.sd       [rs1 rs2 imm] (store64 (add64 (reg rs1) imm) (reg rs2)))
(sem c.addiw    [rd imm]      (set rd (sext32 (add32 (reg rd) imm))))
(sem c.srli     [rd shamt]    (set rd (srl64 (reg rd) shamt)))
(sem c.srai     [rd shamt]    (set rd (sra64 (reg rd) shamt)))
(sem c.subw     [rd rs2]      (set rd (sext32 (sub32 (reg rd) (reg rs2)))))
(sem c.addw     [rd rs2]      (set rd (sext32 (add32 (reg rd) (reg rs2)))))
(sem c.slli     [rd shamt]    (set rd (sll64 (reg rd) shamt)))
(sem c.ldsp     [rd imm]      (set rd (load64 (add64 (reg x2) imm))))
(sem c.sdsp     [rs2 imm]     (store64 (add64 (reg x2) imm) (reg rs2)))

(semantics rvy {:source [riscv-cheri "717e468ba43a6fd6c770d8246b486fc2479c6c5f"], :cap :y128})

(sem yadd    [cd cs1 rs2]     (cset cd (cap-inc-addr (creg cs1) (reg rs2))))
(sem yaddi   [cd cs1 imm]     (cset cd (cap-inc-addr (creg cs1) imm)))
(sem ymv     [cd cs1]         (cset cd (creg cs1)))
(sem yaddrw  [cd cs1 rs2]     (cset cd (cap-set-addr (creg cs1) (reg rs2))))
(sem ysh1add [cd rs1 cs2]     (cset cd (cap-inc-addr (creg cs2) (sll64 (reg rs1) 1))))
(sem ysh2add [cd rs1 cs2]     (cset cd (cap-inc-addr (creg cs2) (sll64 (reg rs1) 2))))
(sem ysh3add [cd rs1 cs2]     (cset cd (cap-inc-addr (creg cs2) (sll64 (reg rs1) 3))))
(sem ysh4add [cd rs1 cs2]     (cset cd (cap-inc-addr (creg cs2) (sll64 (reg rs1) 4))))

(sem ybndsw   [cd cs1 rs2]    (cset cd (cap-set-bounds-exact (creg cs1) (reg rs2))))
(sem ybndswi  [cd cs1 uimm9]
  (cset cd (cap-set-bounds-exact (creg cs1) (cap-decode-bnds-uimm9 uimm9))))
(sem ybndsrw  [cd cs1 rs2]    (cset cd (cap-set-bounds-round (creg cs1) (reg rs2))))
(sem ybndsrdw [cd cs1 rs2]    (cset cd (cap-set-bounds-round-down (creg cs1) (reg rs2))))
(sem yamask   [rd rs1]        (set rd (cap-repr-mask (reg rs1))))

(sem ypermc   [cd cs1 rs2]    (cset cd (cap-clear-perms (creg cs1) (reg rs2))))
(sem yhiw     [cd rs1 rs2]    (cset cd (cap-from-parts (reg rs1) (reg rs2) false)))
(sem yseale   [cd cs2]        (cset cd (cap-seal-entry (creg cs2))))
(sem yunseals [cd cs1 cs2]    (cset cd (cap-unseal-sentry (creg cs1) (creg cs2))))
(sem ybld     [cd cs1 cs2]    (cset cd (cap-build (creg cs1) (creg cs2))))
(sem ymodew   [cd cs1 rs2]    (cset cd (cap-set-mode (creg cs1) (and64 (reg rs2) 1))))
(sem ymodeswy []              (set-ptr-mode :cap))
(sem ymodeswi []              (set-ptr-mode :int))

(sem ybaser [rd cs1]          (set rd (cap-base (creg cs1))))
(sem ypermr [rd cs1]          (set rd (cap-perms (creg cs1))))
(sem ytopr  [rd cs1]          (set rd (cap-top (creg cs1))))
(sem ylenr  [rd cs1]          (set rd (cap-len (creg cs1))))
(sem ytagr  [rd cs1]          (set rd (cap-tag (creg cs1))))
(sem ytyper [rd cs1]          (set rd (cap-type (creg cs1))))
(sem ymoder [rd cs1]          (set rd (cap-mode (creg cs1))))
(sem yhir   [rd cs1]          (set rd (cap-high (creg cs1))))
(sem yeq    [rd cs1 cs2]      (set rd (cap-eq-exact (creg cs1) (creg cs2))))
(sem yss    [rd cs1 cs2]      (set rd (cap-subset (creg cs1) (creg cs2))))

(sem ly        [cd cs1 imm]        (cset cd (load-cap-y (creg cs1) imm)))
(sem sy        [cs1 cs2 imm]       (store-cap-y (creg cs1) imm (creg cs2)))
(sem lr.y      [cd cs1 aq rl]      (cset cd (lr-cap-y (creg cs1) aq rl)))
(sem sc.y      [rd cs1 cs2 aq rl]  (set rd (sc-cap-y (creg cs1) (creg cs2) aq rl)))
(sem amoswap.y [cd cs1 cs2 aq rl]  (cset cd (amoswap-cap-y (creg cs1) (creg cs2) aq rl)))

(sem c.ly   [cd cs1 imm]      (cset cd (load-cap-y (creg cs1) imm)))
(sem c.sy   [cs1 cs2 imm]     (store-cap-y (creg cs1) imm (creg cs2)))
(sem c.lysp [cd imm]          (cset cd (load-cap-y (creg c2) imm)))
(sem c.sysp [cs2 imm]         (store-cap-y (creg c2) imm (creg cs2)))

(sem auipc      [cd imm]      (cset cd (cap-set-addr pcc (add64 (cap-addr pcc) imm))))
(sem jal        [cd imm]
  (let [link (cap-seal-entry (cap-set-addr pcc (add64 (cap-addr pcc) 4)))]
    (seq (set-pcc (cap-jump-rel pcc imm)) (cset cd link))))
(sem jalr       [cd cs1 imm]
  (let [target (creg cs1)
      link   (cap-seal-entry (cap-set-addr pcc (add64 (cap-addr pcc) 4)))]
    (seq (set-pcc (cap-jump-ind target imm)) (cset cd link))))
(sem c.jr       [cs1]         (set-pcc (cap-jump-ind (creg cs1) 0)))
(sem c.jalr     [cs1]
  (let [target (creg cs1)
      link   (cap-seal-entry (cap-set-addr pcc (add64 (cap-addr pcc) 2)))]
    (seq (set-pcc (cap-jump-ind target 0)) (cset c1 link))))
(sem c.mv       [cd cs2]      (cset cd (creg cs2)))
(sem c.addi16sp [imm]         (cset c2 (cap-inc-addr (creg c2) imm)))
(sem c.addi4spn [cd imm]      (cset cd (cap-inc-addr (creg c2) imm)))

(semantics cheriot
  {:source [cheriot-sail "f63521837007c11a587eae60851a407ed8371c4b"], :cap :cheriot64})

(sem cgetperm    [rd cs1]     (set rd (cheriot-perms (creg cs1))))
(sem cgettype    [rd cs1]     (set rd (cheriot-otype (creg cs1))))
(sem cgetbase    [rd cs1]     (set rd (cheriot-base (creg cs1))))
(sem cgetlen     [rd cs1]     (set rd (cheriot-len (creg cs1))))
(sem cgettag     [rd cs1]     (set rd (cheriot-tag (creg cs1))))
(sem cgetaddr    [rd cs1]     (set rd (cheriot-addr (creg cs1))))
(sem cgethigh    [rd cs1]     (set rd (cheriot-high (creg cs1))))
(sem cgettop     [rd cs1]     (set rd (cheriot-top (creg cs1))))
(sem csub        [rd cs1 cs2]
  (set rd (sub32 (cheriot-addr (creg cs1)) (cheriot-addr (creg cs2)))))
(sem ctestsubset [rd cs1 cs2] (set rd (cheriot-subset (creg cs1) (creg cs2))))
(sem cseqx       [rd cs1 cs2] (set rd (cheriot-eq-exact (creg cs1) (creg cs2))))

(sem cmove       [cd cs1]     (cset cd (creg cs1)))
(sem ccleartag   [cd cs1]     (cset cd (cheriot-clear-tag (creg cs1))))
(sem csetaddr    [cd cs1 rs2] (cset cd (cheriot-set-addr (creg cs1) (reg rs2))))
(sem cincaddr    [cd cs1 rs2] (cset cd (cheriot-inc-addr (creg cs1) (reg rs2))))
(sem cincaddrimm [cd cs1 imm] (cset cd (cheriot-inc-addr (creg cs1) imm)))
(sem csethigh    [cd cs1 rs2] (cset cd (cheriot-set-high (creg cs1) (reg rs2))))
(sem auicgp      [cd imm]     (cset cd (cheriot-inc-addr (creg c3) imm)))
(sem auipcc      [cd imm]     (cset cd (cheriot-set-addr pcc (add32 (cheriot-addr pcc) imm))))

(sem csetbounds          [cd cs1 rs2] (cset cd (cheriot-set-bounds (creg cs1) (reg rs2))))
(sem csetboundsexact     [cd cs1 rs2] (cset cd (cheriot-set-bounds-exact (creg cs1) (reg rs2))))
(sem csetboundsrounddown [cd cs1 rs2]
  (cset cd (cheriot-set-bounds-round-down (creg cs1) (reg rs2))))
(sem csetboundsimm       [cd cs1 imm] (cset cd (cheriot-set-bounds (creg cs1) imm)))
(sem crrl                [rd rs1]     (set rd (cheriot-repr-len (reg rs1))))
(sem cram                [rd rs1]     (set rd (cheriot-repr-mask (reg rs1))))

(sem candperm   [cd cs1 rs2]  (cset cd (cheriot-and-perms (creg cs1) (and32 (reg rs2) 0xfff))))
(sem cseal      [cd cs1 cs2]  (cset cd (cheriot-seal (creg cs1) (creg cs2))))
(sem cunseal    [cd cs1 cs2]  (cset cd (cheriot-unseal (creg cs1) (creg cs2))))
(sem cspecialrw [cd scr cs1]  (cset cd (cheriot-scr-rw scr cs1 (creg cs1))))

(sem cjal  [cd imm]
  (let [link (cheriot-link pcc cd 4)]
    (seq (set-pcc (cheriot-jump-rel pcc imm)) (cset cd link))))
(sem cjalr [cd cs1 imm]
  (let [target (creg cs1)
      link   (cheriot-link pcc cd 4)]
    (seq (set-pcc (cheriot-jump-ind target cd cs1 imm)) (cset cd link))))

(sem lc         [cd cs1 imm]       (cset cd (load-cap-cheriot (creg cs1) imm)))
(sem sc         [cs1 cs2 imm]      (store-cap-cheriot (creg cs1) imm (creg cs2)))
(sem clr.c      [cd cs1 aq rl]     (cset cd (lr-cap-cheriot (creg cs1) aq rl)))
(sem csc.c      [rd cs1 cs2 aq rl] (set rd (sc-cap-cheriot (creg cs1) (creg cs2) aq rl)))
(sem camoswap.c [cd cs1 cs2 aq rl] (cset cd (amoswap-cap-cheriot (creg cs1) (creg cs2) aq rl)))

(sem c.clc           [cd cs1 imm]  (cset cd (load-cap-cheriot (creg cs1) imm)))
(sem c.csc           [cs1 cs2 imm] (store-cap-cheriot (creg cs1) imm (creg cs2)))
(sem c.clcsp         [cd imm]      (cset cd (load-cap-cheriot (creg c2) imm)))
(sem c.cscsp         [cs2 imm]     (store-cap-cheriot (creg c2) imm (creg cs2)))
(sem c.cincaddr16csp [imm]         (cset c2 (cheriot-inc-addr (creg c2) imm)))
(sem c.cincaddr4cspn [cd imm]      (cset cd (cheriot-inc-addr (creg c2) imm)))
(sem c.cjal          [imm]
  (let [link (cheriot-link pcc c1 2)]
    (seq (set-pcc (cheriot-jump-rel pcc imm)) (cset c1 link))))
(sem c.cjr           [cs1]         (set-pcc (cheriot-jump-ind (creg cs1) c0 cs1 0)))
(sem c.cjalr         [cs1]
  (let [target (creg cs1)
      link   (cheriot-link pcc c1 2)]
    (seq (set-pcc (cheriot-jump-ind target c1 cs1 0)) (cset c1 link))))
