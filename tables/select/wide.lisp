;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(select-rule wadd-wrap
  {:priority 0, :match (add.wrap ?x ?y), :type wide,
    :emit
    [(add ?d.lo ?x.lo ?y.lo) (sltu ?t1 ?d.lo ?x.lo) (add ?d.hi ?x.hi ?y.hi)
      (add ?d.hi ?d.hi ?t1)]})
(select-rule wsub-wrap
  {:priority 0, :match (sub.wrap ?x ?y), :type wide,
    :emit
    [(sltu ?t1 ?x.lo ?y.lo) (sub ?d.lo ?x.lo ?y.lo) (sub ?d.hi ?x.hi ?y.hi)
      (sub ?d.hi ?d.hi ?t1)]})
(select-rule wadd-trap-signed
  {:priority 0, :match (add.trap ?x ?y), :type [wide signed],
    :emit
    [(add ?d.lo ?x.lo ?y.lo) (sltu ?t1 ?d.lo ?x.lo) (add ?d.hi ?x.hi ?y.hi)
      (add ?d.hi ?d.hi ?t1) (xor ?t2 ?d.hi ?x.hi) (xor ?t3 ?d.hi ?y.hi) (and ?t2 ?t2 ?t3)
      (blt ?t2 zero (trap T05))]})
(select-rule wadd-trap-unsigned
  {:priority 0, :match (add.trap ?x ?y), :type [wide unsigned],
    :emit
    [(add ?d.lo ?x.lo ?y.lo) (sltu ?t1 ?d.lo ?x.lo) (add ?d.hi ?x.hi ?y.hi)
      (add ?d.hi ?d.hi ?t1) (bltu ?d.hi ?x.hi (trap T05)) (bne ?d.hi ?x.hi ?l1)
      (bltu ?d.lo ?x.lo (trap T05)) (label ?l1)]})
(select-rule wsub-trap-signed
  {:priority 0, :match (sub.trap ?x ?y), :type [wide signed],
    :emit
    [(sltu ?t1 ?x.lo ?y.lo) (sub ?d.lo ?x.lo ?y.lo) (sub ?d.hi ?x.hi ?y.hi)
      (sub ?d.hi ?d.hi ?t1) (xor ?t2 ?x.hi ?y.hi) (xor ?t3 ?d.hi ?x.hi) (and ?t2 ?t2 ?t3)
      (blt ?t2 zero (trap T05))]})
(select-rule wsub-trap-unsigned
  {:priority 0, :match (sub.trap ?x ?y), :type [wide unsigned],
    :emit
    [(bltu ?x.hi ?y.hi (trap T05)) (bne ?x.hi ?y.hi ?l1) (bltu ?x.lo ?y.lo (trap T05))
      (label ?l1) (sltu ?t1 ?x.lo ?y.lo) (sub ?d.lo ?x.lo ?y.lo) (sub ?d.hi ?x.hi ?y.hi)
      (sub ?d.hi ?d.hi ?t1)]})
(select-rule wadd-sat-signed
  {:priority 0, :match (add.sat ?x ?y), :type [wide signed],
    :emit
    [(add ?d.lo ?x.lo ?y.lo) (sltu ?t1 ?d.lo ?x.lo) (add ?d.hi ?x.hi ?y.hi)
      (add ?d.hi ?d.hi ?t1) (xor ?t2 ?d.hi ?x.hi) (xor ?t3 ?d.hi ?y.hi) (and ?t2 ?t2 ?t3)
      (bge ?t2 zero ?l2) (srai ?t4 ?x.hi ?xlen-1) (xori ?d.lo ?t4 -1) (li ?t5 ?xmax)
      (xor ?d.hi ?t4 ?t5) (label ?l2)]})
(select-rule wadd-sat-unsigned
  {:priority 0, :match (add.sat ?x ?y), :type [wide unsigned],
    :emit
    [(add ?d.lo ?x.lo ?y.lo) (sltu ?t1 ?d.lo ?x.lo) (add ?d.hi ?x.hi ?y.hi)
      (add ?d.hi ?d.hi ?t1) (bltu ?d.hi ?x.hi ?l1) (bne ?d.hi ?x.hi ?l2) (bgeu ?d.lo ?x.lo ?l2)
      (label ?l1) (addi ?d.lo zero -1) (addi ?d.hi zero -1) (label ?l2)]})
(select-rule wsub-sat-signed
  {:priority 0, :match (sub.sat ?x ?y), :type [wide signed],
    :emit
    [(sltu ?t1 ?x.lo ?y.lo) (sub ?d.lo ?x.lo ?y.lo) (sub ?d.hi ?x.hi ?y.hi)
      (sub ?d.hi ?d.hi ?t1) (xor ?t2 ?x.hi ?y.hi) (xor ?t3 ?d.hi ?x.hi) (and ?t2 ?t2 ?t3)
      (bge ?t2 zero ?l2) (srai ?t4 ?x.hi ?xlen-1) (xori ?d.lo ?t4 -1) (li ?t5 ?xmax)
      (xor ?d.hi ?t4 ?t5) (label ?l2)]})
(select-rule wsub-sat-unsigned
  {:priority 0, :match (sub.sat ?x ?y), :type [wide unsigned],
    :emit
    [(bltu ?x.hi ?y.hi ?l1) (bne ?x.hi ?y.hi ?l3) (bgeu ?x.lo ?y.lo ?l3) (label ?l1)
      (addi ?d.lo zero 0) (addi ?d.hi zero 0) (jal zero ?l2) (label ?l3) (sltu ?t1 ?x.lo ?y.lo)
      (sub ?d.lo ?x.lo ?y.lo) (sub ?d.hi ?x.hi ?y.hi) (sub ?d.hi ?d.hi ?t1) (label ?l2)]})

(select-rule wmul-wrap-m
  {:priority 5, :requires m, :match (mul.wrap ?x ?y), :type wide,
    :emit
    [(mul ?d.lo ?x.lo ?y.lo) (mulhu ?t1 ?x.lo ?y.lo) (mul ?t2 ?x.lo ?y.hi) (mul ?t3 ?x.hi ?y.lo)
      (add ?d.hi ?t1 ?t2) (add ?d.hi ?d.hi ?t3)]})
(select-rule wmul-trap-unsigned-m
  {:priority 5, :requires m, :match (mul.trap ?x ?y), :type [wide unsigned],
    :emit
    [(beq ?x.hi zero ?l1) (bne ?y.hi zero (trap T05)) (label ?l1) (mulhu ?t1 ?x.lo ?y.hi)
      (bne ?t1 zero (trap T05)) (mulhu ?t1 ?x.hi ?y.lo) (bne ?t1 zero (trap T05))
      (mulhu ?t1 ?x.lo ?y.lo) (mul ?t2 ?x.lo ?y.hi) (mul ?t3 ?x.hi ?y.lo) (or ?t2 ?t2 ?t3)
      (add ?d.hi ?t1 ?t2) (bltu ?d.hi ?t1 (trap T05)) (mul ?d.lo ?x.lo ?y.lo)]})
(select-rule wmul-trap-signed-m
  {:priority 5, :requires m, :match (mul.trap ?x ?y), :type [wide signed],
    :emit
    [(mulhu ?t1 ?x.lo ?y.lo) (mul ?t2 ?x.lo ?y.hi) (mul ?t3 ?x.hi ?y.lo) (add ?t4 ?t1 ?t2)
      (sltu ?t5 ?t4 ?t1) (add ?d.hi ?t4 ?t3) (sltu ?t6 ?d.hi ?t4) (add ?t5 ?t5 ?t6)
      (mulhsu ?t1 ?y.hi ?x.lo) (mulhsu ?t2 ?x.hi ?y.lo) (add ?t3 ?t1 ?t2) (sltu ?t4 ?t3 ?t1)
      (srai ?t1 ?t1 ?xlen-1) (srai ?t2 ?t2 ?xlen-1) (add ?t1 ?t1 ?t2) (add ?t1 ?t1 ?t4)
      (mul ?t2 ?x.hi ?y.hi) (add ?t4 ?t3 ?t2) (sltu ?t6 ?t4 ?t3) (mulh ?t2 ?x.hi ?y.hi)
      (add ?t1 ?t1 ?t2) (add ?t1 ?t1 ?t6) (add ?t3 ?t4 ?t5) (sltu ?t6 ?t3 ?t4) (add ?t1 ?t1 ?t6)
      (srai ?t2 ?d.hi ?xlen-1) (bne ?t3 ?t2 (trap T05)) (bne ?t1 ?t2 (trap T05))
      (mul ?d.lo ?x.lo ?y.lo)]})
(select-rule wmul-wrap
  {:priority 0, :match (mul.wrap ?x ?y), :type wide,
    :emit (call ?wmul ((arg ?x) (arg ?y)) (arg ?d))})
(select-rule wmul-trap
  {:priority 0, :match (mul.trap ?x ?y), :type wide,
    :emit (call ?mul-trap ((arg ?x) (arg ?y)) (arg ?d))})
(select-rule wmul-sat
  {:priority 0, :match (mul.sat ?x ?y), :type wide,
    :emit (call ?mul-sat ((arg ?x) (arg ?y)) (arg ?d))})

(select-rule wdiv-signed
  {:priority 0, :match (div ?x ?y), :type [wide signed],
    :emit
    [(or ?t1 ?y.lo ?y.hi) (beq ?t1 zero (trap T06)) (call ?wdiv ((arg ?x) (arg ?y)) (arg ?d))]})
(select-rule wdiv-unsigned
  {:priority 0, :match (div ?x ?y), :type [wide unsigned],
    :emit
    [(or ?t1 ?y.lo ?y.hi) (beq ?t1 zero (trap T06))
      (call ?wdivu ((arg ?x) (arg ?y)) (arg ?d))]})
(select-rule wdiv-trap-signed
  {:priority 0, :match (div.trap ?x ?y), :type [wide signed],
    :emit
    [(or ?t1 ?y.lo ?y.hi) (beq ?t1 zero (trap T06)) (and ?t2 ?y.lo ?y.hi) (addi ?t3 zero -1)
      (bne ?t2 ?t3 ?l1) (bne ?x.lo zero ?l1) (li ?t4 ?min.hi) (beq ?x.hi ?t4 (trap T05))
      (label ?l1) (call ?wdiv ((arg ?x) (arg ?y)) (arg ?d))]})
(select-rule wdiv-trap-unsigned
  {:priority 0, :match (div.trap ?x ?y), :type [wide unsigned],
    :emit
    [(or ?t1 ?y.lo ?y.hi) (beq ?t1 zero (trap T06))
      (call ?wdivu ((arg ?x) (arg ?y)) (arg ?d))]})
(select-rule wrem-signed
  {:priority 0, :match (rem ?x ?y), :type [wide signed],
    :emit
    [(or ?t1 ?y.lo ?y.hi) (beq ?t1 zero (trap T06)) (call ?wrem ((arg ?x) (arg ?y)) (arg ?d))]})
(select-rule wrem-unsigned
  {:priority 0, :match (rem ?x ?y), :type [wide unsigned],
    :emit
    [(or ?t1 ?y.lo ?y.hi) (beq ?t1 zero (trap T06))
      (call ?wremu ((arg ?x) (arg ?y)) (arg ?d))]})
(select-rule wrem-trap-signed
  {:priority 0, :match (rem.trap ?x ?y), :type [wide signed],
    :emit
    [(or ?t1 ?y.lo ?y.hi) (beq ?t1 zero (trap T06)) (call ?wrem ((arg ?x) (arg ?y)) (arg ?d))]})
(select-rule wrem-trap-unsigned
  {:priority 0, :match (rem.trap ?x ?y), :type [wide unsigned],
    :emit
    [(or ?t1 ?y.lo ?y.hi) (beq ?t1 zero (trap T06))
      (call ?wremu ((arg ?x) (arg ?y)) (arg ?d))]})

(select-rule wshl-mask
  {:priority 0, :match (shl.mask ?x ?y), :type wide,
    :emit
    [(andi ?t1 ?y.lo ?bits-1) (addi ?t2 ?t1 ?-xlen) (blt ?t2 zero ?l1) (sll ?d.hi ?x.lo ?t2)
      (addi ?d.lo zero 0) (jal zero ?l2) (label ?l1) (xori ?t3 ?t1 ?xlen-1) (srli ?t4 ?x.lo 1)
      (srl ?t4 ?t4 ?t3) (sll ?d.lo ?x.lo ?t1) (sll ?d.hi ?x.hi ?t1) (or ?d.hi ?d.hi ?t4)
      (label ?l2)]})
(select-rule wshr-mask
  {:priority 0, :match (shr.mask ?x ?y), :type wide,
    :emit
    [(andi ?t1 ?y.lo ?bits-1) (addi ?t2 ?t1 ?-xlen) (blt ?t2 zero ?l1) (srl ?d.lo ?x.hi ?t2)
      (addi ?d.hi zero 0) (jal zero ?l2) (label ?l1) (xori ?t3 ?t1 ?xlen-1) (slli ?t4 ?x.hi 1)
      (sll ?t4 ?t4 ?t3) (srl ?d.lo ?x.lo ?t1) (srl ?d.hi ?x.hi ?t1) (or ?d.lo ?d.lo ?t4)
      (label ?l2)]})
(select-rule wshr-trap
  {:priority 0, :match (shr.trap ?x ?y), :type wide,
    :emit
    [(bne ?y.hi zero (trap T05)) (sltiu ?t1 ?y.lo ?bits) (beq ?t1 zero (trap T05))
      (andi ?t1 ?y.lo ?bits-1) (addi ?t2 ?t1 ?-xlen) (blt ?t2 zero ?l1) (srl ?d.lo ?x.hi ?t2)
      (addi ?d.hi zero 0) (jal zero ?l2) (label ?l1) (xori ?t3 ?t1 ?xlen-1) (slli ?t4 ?x.hi 1)
      (sll ?t4 ?t4 ?t3) (srl ?d.lo ?x.lo ?t1) (srl ?d.hi ?x.hi ?t1) (or ?d.lo ?d.lo ?t4)
      (label ?l2)]})
(select-rule wsar-mask
  {:priority 0, :match (sar.mask ?x ?y), :type wide,
    :emit
    [(andi ?t1 ?y.lo ?bits-1) (addi ?t2 ?t1 ?-xlen) (blt ?t2 zero ?l1) (sra ?d.lo ?x.hi ?t2)
      (srai ?d.hi ?x.hi ?xlen-1) (jal zero ?l2) (label ?l1) (xori ?t3 ?t1 ?xlen-1)
      (slli ?t4 ?x.hi 1) (sll ?t4 ?t4 ?t3) (srl ?d.lo ?x.lo ?t1) (sra ?d.hi ?x.hi ?t1)
      (or ?d.lo ?d.lo ?t4) (label ?l2)]})
(select-rule wsar-trap
  {:priority 0, :match (sar.trap ?x ?y), :type wide,
    :emit
    [(bne ?y.hi zero (trap T05)) (sltiu ?t1 ?y.lo ?bits) (beq ?t1 zero (trap T05))
      (andi ?t1 ?y.lo ?bits-1) (addi ?t2 ?t1 ?-xlen) (blt ?t2 zero ?l1) (sra ?d.lo ?x.hi ?t2)
      (srai ?d.hi ?x.hi ?xlen-1) (jal zero ?l2) (label ?l1) (xori ?t3 ?t1 ?xlen-1)
      (slli ?t4 ?x.hi 1) (sll ?t4 ?t4 ?t3) (srl ?d.lo ?x.lo ?t1) (sra ?d.hi ?x.hi ?t1)
      (or ?d.lo ?d.lo ?t4) (label ?l2)]})
(select-rule wshl-trap-signed
  {:priority 0, :match (shl.trap ?x ?y), :type [wide signed],
    :emit
    [(bne ?y.hi zero (trap T05)) (sltiu ?t1 ?y.lo ?bits) (beq ?t1 zero (trap T05))
      (andi ?t1 ?y.lo ?bits-1) (addi ?t2 ?t1 ?-xlen) (blt ?t2 zero ?l1) (sll ?d.hi ?x.lo ?t2)
      (addi ?d.lo zero 0) (jal zero ?l2) (label ?l1) (xori ?t3 ?t1 ?xlen-1) (srli ?t4 ?x.lo 1)
      (srl ?t4 ?t4 ?t3) (sll ?d.lo ?x.lo ?t1) (sll ?d.hi ?x.hi ?t1) (or ?d.hi ?d.hi ?t4)
      (label ?l2) (addi ?t6 ?t1 ?-xlen) (blt ?t6 zero ?l3) (sra ?t5.lo ?d.hi ?t6)
      (srai ?t5.hi ?d.hi ?xlen-1) (jal zero ?l4) (label ?l3) (xori ?t7 ?t1 ?xlen-1)
      (slli ?t8 ?d.hi 1) (sll ?t8 ?t8 ?t7) (srl ?t5.lo ?d.lo ?t1) (sra ?t5.hi ?d.hi ?t1)
      (or ?t5.lo ?t5.lo ?t8) (label ?l4) (bne ?t5.lo ?x.lo (trap T05))
      (bne ?t5.hi ?x.hi (trap T05))]})
(select-rule wshl-trap-unsigned
  {:priority 0, :match (shl.trap ?x ?y), :type [wide unsigned],
    :emit
    [(bne ?y.hi zero (trap T05)) (sltiu ?t1 ?y.lo ?bits) (beq ?t1 zero (trap T05))
      (andi ?t1 ?y.lo ?bits-1) (addi ?t2 ?t1 ?-xlen) (blt ?t2 zero ?l1) (sll ?d.hi ?x.lo ?t2)
      (addi ?d.lo zero 0) (jal zero ?l2) (label ?l1) (xori ?t3 ?t1 ?xlen-1) (srli ?t4 ?x.lo 1)
      (srl ?t4 ?t4 ?t3) (sll ?d.lo ?x.lo ?t1) (sll ?d.hi ?x.hi ?t1) (or ?d.hi ?d.hi ?t4)
      (label ?l2) (addi ?t6 ?t1 ?-xlen) (blt ?t6 zero ?l3) (srl ?t5.lo ?d.hi ?t6)
      (addi ?t5.hi zero 0) (jal zero ?l4) (label ?l3) (xori ?t7 ?t1 ?xlen-1) (slli ?t8 ?d.hi 1)
      (sll ?t8 ?t8 ?t7) (srl ?t5.lo ?d.lo ?t1) (srl ?t5.hi ?d.hi ?t1) (or ?t5.lo ?t5.lo ?t8)
      (label ?l4) (bne ?t5.lo ?x.lo (trap T05)) (bne ?t5.hi ?x.hi (trap T05))]})

(select-rule wand
  {:priority 0, :match (and ?x ?y), :type wide,
    :emit [(and ?d.lo ?x.lo ?y.lo) (and ?d.hi ?x.hi ?y.hi)]})
(select-rule wor
  {:priority 0, :match (or ?x ?y), :type wide,
    :emit [(or ?d.lo ?x.lo ?y.lo) (or ?d.hi ?x.hi ?y.hi)]})
(select-rule wxor
  {:priority 0, :match (xor ?x ?y), :type wide,
    :emit [(xor ?d.lo ?x.lo ?y.lo) (xor ?d.hi ?x.hi ?y.hi)]})
(select-rule wnot
  {:priority 0, :match (not ?x), :type wide,
    :emit [(xori ?d.lo ?x.lo -1) (xori ?d.hi ?x.hi -1)]})

(select-rule weq
  {:priority 0, :match (eq ?x ?y), :type wide,
    :emit [(xor ?t1 ?x.lo ?y.lo) (xor ?t2 ?x.hi ?y.hi) (or ?t1 ?t1 ?t2) (sltiu ?d ?t1 1)]})
(select-rule wne
  {:priority 0, :match (ne ?x ?y), :type wide,
    :emit [(xor ?t1 ?x.lo ?y.lo) (xor ?t2 ?x.hi ?y.hi) (or ?t1 ?t1 ?t2) (sltu ?d zero ?t1)]})
(select-rule wlt-signed
  {:priority 1, :match (lt ?x ?y), :type [wide signed],
    :emit
    [(slt ?t1 ?x.hi ?y.hi) (xor ?t2 ?x.hi ?y.hi) (sltiu ?t2 ?t2 1) (sltu ?t3 ?x.lo ?y.lo)
      (and ?t2 ?t2 ?t3) (or ?d ?t1 ?t2)]})
(select-rule wgt-signed
  {:priority 1, :match (gt ?x ?y), :type [wide signed],
    :emit
    [(slt ?t1 ?y.hi ?x.hi) (xor ?t2 ?y.hi ?x.hi) (sltiu ?t2 ?t2 1) (sltu ?t3 ?y.lo ?x.lo)
      (and ?t2 ?t2 ?t3) (or ?d ?t1 ?t2)]})
(select-rule wle-signed
  {:priority 1, :match (le ?x ?y), :type [wide signed],
    :emit
    [(slt ?t1 ?y.hi ?x.hi) (xor ?t2 ?y.hi ?x.hi) (sltiu ?t2 ?t2 1) (sltu ?t3 ?y.lo ?x.lo)
      (and ?t2 ?t2 ?t3) (or ?t4 ?t1 ?t2) (xori ?d ?t4 1)]})
(select-rule wge-signed
  {:priority 1, :match (ge ?x ?y), :type [wide signed],
    :emit
    [(slt ?t1 ?x.hi ?y.hi) (xor ?t2 ?x.hi ?y.hi) (sltiu ?t2 ?t2 1) (sltu ?t3 ?x.lo ?y.lo)
      (and ?t2 ?t2 ?t3) (or ?t4 ?t1 ?t2) (xori ?d ?t4 1)]})
(select-rule wlt
  {:priority 0, :match (lt ?x ?y), :type wide,
    :emit
    [(sltu ?t1 ?x.hi ?y.hi) (xor ?t2 ?x.hi ?y.hi) (sltiu ?t2 ?t2 1) (sltu ?t3 ?x.lo ?y.lo)
      (and ?t2 ?t2 ?t3) (or ?d ?t1 ?t2)]})
(select-rule wgt
  {:priority 0, :match (gt ?x ?y), :type wide,
    :emit
    [(sltu ?t1 ?y.hi ?x.hi) (xor ?t2 ?y.hi ?x.hi) (sltiu ?t2 ?t2 1) (sltu ?t3 ?y.lo ?x.lo)
      (and ?t2 ?t2 ?t3) (or ?d ?t1 ?t2)]})
(select-rule wle
  {:priority 0, :match (le ?x ?y), :type wide,
    :emit
    [(sltu ?t1 ?y.hi ?x.hi) (xor ?t2 ?y.hi ?x.hi) (sltiu ?t2 ?t2 1) (sltu ?t3 ?y.lo ?x.lo)
      (and ?t2 ?t2 ?t3) (or ?t4 ?t1 ?t2) (xori ?d ?t4 1)]})
(select-rule wge
  {:priority 0, :match (ge ?x ?y), :type wide,
    :emit
    [(sltu ?t1 ?x.hi ?y.hi) (xor ?t2 ?x.hi ?y.hi) (sltiu ?t2 ?t2 1) (sltu ?t3 ?x.lo ?y.lo)
      (and ?t2 ?t2 ?t3) (or ?t4 ?t1 ?t2) (xori ?d ?t4 1)]})

(select-rule to-wide
  {:priority 1, :match (cast ?x), :result wide,
    :emit [(value-source ?d.lo ?x) (addi ?d.hi zero 0)]})
(select-rule to-wide-signed
  {:priority 2, :match (cast ?x), :type signed, :result wide,
    :emit [(addi ?d.lo ?x 0) (srai ?d.hi ?d.lo ?xlen-1)]})
(select-rule to-wide-sat-unsigned
  {:priority 1, :match (cast.sat ?x), :type unsigned, :result wide,
    :emit [(value-source ?d.lo ?x) (addi ?d.hi zero 0)]})
(select-rule to-wide-sat-signed
  {:priority 1, :match (cast.sat ?x), :type signed, :result [wide signed],
    :emit [(addi ?d.lo ?x 0) (srai ?d.hi ?x ?xlen-1)]})
(select-rule to-wide-sat-signed-unsigned
  {:priority 1, :match (cast.sat ?x), :type signed, :result [wide unsigned],
    :emit
    [(addi ?d.lo ?x 0) (addi ?d.hi zero 0) (bge ?x zero ?l1) (addi ?d.lo zero 0) (label ?l1)]})
(select-rule to-wide-trap-unsigned
  {:priority 1, :match (cast.trap ?x), :type unsigned, :result wide,
    :emit [(value-source ?d.lo ?x) (addi ?d.hi zero 0)]})
(select-rule to-wide-trap-signed
  {:priority 1, :match (cast.trap ?x), :type signed, :result [wide signed],
    :emit [(addi ?d.lo ?x 0) (srai ?d.hi ?x ?xlen-1)]})
(select-rule to-wide-trap-signed-unsigned
  {:priority 1, :match (cast.trap ?x), :type signed, :result [wide unsigned],
    :emit [(blt ?x zero (trap T05)) (addi ?d.lo ?x 0) (addi ?d.hi zero 0)]})

(select-rule wide-cast
  {:priority 3, :match (cast ?x), :type wide, :result wide,
    :emit [(addi ?d.lo ?x.lo 0) (addi ?d.hi ?x.hi 0)]})
(select-rule wide-bits
  {:priority 3, :match (cast.bits ?x), :type wide, :result wide,
    :emit [(addi ?d.lo ?x.lo 0) (addi ?d.hi ?x.hi 0)]})
(select-rule wide-sat-to-unsigned
  {:priority 3, :match (cast.sat ?x), :type [wide signed], :result [wide unsigned],
    :emit
    [(addi ?d.lo ?x.lo 0) (addi ?d.hi ?x.hi 0) (bge ?x.hi zero ?l1) (addi ?d.lo zero 0)
      (addi ?d.hi zero 0) (label ?l1)]})
(select-rule wide-sat-to-signed
  {:priority 3, :match (cast.sat ?x), :type [wide unsigned], :result [wide signed],
    :emit
    [(addi ?d.lo ?x.lo 0) (addi ?d.hi ?x.hi 0) (bge ?x.hi zero ?l1) (addi ?d.lo zero -1)
      (li ?d.hi ?xmax) (label ?l1)]})
(select-rule wide-trap
  {:priority 2, :match (cast.trap ?x), :type wide, :result wide,
    :emit [(addi ?d.lo ?x.lo 0) (addi ?d.hi ?x.hi 0)]})
(select-rule wide-trap-to-unsigned
  {:priority 3, :match (cast.trap ?x), :type [wide signed], :result [wide unsigned],
    :emit [(blt ?x.hi zero (trap T05)) (addi ?d.lo ?x.lo 0) (addi ?d.hi ?x.hi 0)]})
(select-rule wide-trap-to-signed
  {:priority 3, :match (cast.trap ?x), :type [wide unsigned], :result [wide signed],
    :emit [(blt ?x.hi zero (trap T05)) (addi ?d.lo ?x.lo 0) (addi ?d.hi ?x.hi 0)]})

(select-rule from-wide {:priority 0, :match (cast ?x), :type wide, :emit (rnormalize ?d ?x.lo)})
(select-rule from-wide-sat-signed
  {:priority 0, :match (cast.sat ?x), :type [wide signed],
    :emit
    [(addi ?d ?x.lo 0) (lit ?t1 ?rmin) (blt ?x.hi ?t1.hi ?l1) (bne ?x.hi ?t1.hi ?l2)
      (bgeu ?x.lo ?t1.lo ?l2) (label ?l1) (li ?d ?rmin.lo) (jal zero ?l4) (label ?l2)
      (lit ?t2 ?rmax) (blt ?t2.hi ?x.hi ?l3) (bne ?x.hi ?t2.hi ?l4) (bgeu ?t2.lo ?x.lo ?l4)
      (label ?l3) (li ?d ?rmax.lo) (label ?l4) (rnormalize ?d ?d)]})
(select-rule from-wide-sat-unsigned
  {:priority 0, :match (cast.sat ?x), :type [wide unsigned],
    :emit
    [(addi ?d ?x.lo 0) (lit ?t2 ?rmax) (bltu ?t2.hi ?x.hi ?l3) (bne ?x.hi ?t2.hi ?l4)
      (bgeu ?t2.lo ?x.lo ?l4) (label ?l3) (li ?d ?rmax.lo) (label ?l4) (rnormalize ?d ?d)]})
(select-rule from-wide-trap-signed
  {:priority 0, :match (cast.trap ?x), :type [wide signed],
    :emit
    [(lit ?t1 ?rmin) (blt ?x.hi ?t1.hi (trap T05)) (bne ?x.hi ?t1.hi ?l2)
      (bltu ?x.lo ?t1.lo (trap T05)) (label ?l2) (lit ?t2 ?rmax) (blt ?t2.hi ?x.hi (trap T05))
      (bne ?x.hi ?t2.hi ?l4) (bltu ?t2.lo ?x.lo (trap T05)) (label ?l4) (rnormalize ?d ?x.lo)]})
(select-rule from-wide-trap-unsigned
  {:priority 0, :match (cast.trap ?x), :type [wide unsigned],
    :emit
    [(lit ?t2 ?rmax) (bltu ?t2.hi ?x.hi (trap T05)) (bne ?x.hi ?t2.hi ?l4)
      (bltu ?t2.lo ?x.lo (trap T05)) (label ?l4) (rnormalize ?d ?x.lo)]})
