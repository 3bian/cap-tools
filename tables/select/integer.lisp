;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(select-rule add-wrap {:priority 0, :match (add.wrap ?x ?y), :type xlen, :emit (add ?d ?x ?y)})
(select-rule add-wrap-word
  {:priority 0, :match (add.wrap ?x ?y), :type word, :emit (addw ?d ?x ?y)})
(select-rule add-wrap-narrow
  {:priority 0, :match (add.wrap ?x ?y), :type narrow,
    :emit [(add ?t1 ?x ?y) (normalize ?d ?t1)]})
(select-rule sub-wrap {:priority 0, :match (sub.wrap ?x ?y), :type xlen, :emit (sub ?d ?x ?y)})
(select-rule sub-wrap-word
  {:priority 0, :match (sub.wrap ?x ?y), :type word, :emit (subw ?d ?x ?y)})
(select-rule sub-wrap-narrow
  {:priority 0, :match (sub.wrap ?x ?y), :type narrow,
    :emit [(sub ?t1 ?x ?y) (normalize ?d ?t1)]})
(select-rule add-wrap-imm
  {:priority 1, :match (add.wrap ?x ?y), :type xlen, :immediate [?y 12], :emit (addi ?d ?x ?y)})
(select-rule add-wrap-word-imm
  {:priority 1, :match (add.wrap ?x ?y), :type word, :immediate [?y 12],
    :emit (addiw ?d ?x ?y)})
(select-rule mul-wrap-m
  {:priority 5, :requires m, :match (mul.wrap ?x ?y), :type xlen, :emit (mul ?d ?x ?y)})
(select-rule mul-wrap-word-m
  {:priority 5, :requires m, :match (mul.wrap ?x ?y), :type word, :emit (mulw ?d ?x ?y)})
(select-rule mul-wrap-narrow-m
  {:priority 5, :requires m, :match (mul.wrap ?x ?y), :type narrow,
    :emit [(mul ?t1 ?x ?y) (normalize ?d ?t1)]})
(select-rule mul-wrap
  {:priority 0, :match (mul.wrap ?x ?y), :type xlen,
    :emit (call ?mul ((int ?x) (int ?y)) (int ?d))})
(select-rule mul-wrap-word
  {:priority 0, :match (mul.wrap ?x ?y), :type word,
    :emit [(call ?mul ((int ?x) (int ?y)) (int ?t1)) (addiw ?d ?t1 0)]})
(select-rule mul-wrap-narrow
  {:priority 0, :match (mul.wrap ?x ?y), :type narrow,
    :emit [(call ?mul ((int ?x) (int ?y)) (int ?t1)) (normalize ?d ?t1)]})

(select-rule add-trap-signed
  {:priority 0, :match (add.trap ?x ?y), :type [signed xlen],
    :emit [(add ?d ?x ?y) (slt ?t1 ?y zero) (slt ?t2 ?d ?x) (bne ?t1 ?t2 (trap T05))]})
(select-rule add-trap-unsigned
  {:priority 0, :match (add.trap ?x ?y), :type [unsigned xlen],
    :emit [(add ?d ?x ?y) (bltu ?d ?x (trap T05))]})
(select-rule add-trap-word-signed
  {:priority 0, :match (add.trap ?x ?y), :type [signed word],
    :emit [(add ?t1 ?x ?y) (addw ?d ?x ?y) (bne ?t1 ?d (trap T05))]})
(select-rule add-trap-word-unsigned
  {:priority 0, :match (add.trap ?x ?y), :type [unsigned word],
    :emit [(addw ?d ?x ?y) (bltu ?d ?x (trap T05))]})
(select-rule add-trap-narrow-signed
  {:priority 0, :match (add.trap ?x ?y), :type [signed narrow],
    :emit [(add ?d ?x ?y) (slli ?t6 ?d ?shift) (srai ?t7 ?t6 ?shift) (bne ?t7 ?d (trap T05))]})
(select-rule add-trap-narrow-unsigned
  {:priority 0, :match (add.trap ?x ?y), :type [unsigned narrow],
    :emit [(add ?d ?x ?y) (srli ?t6 ?d ?bits) (bne ?t6 zero (trap T05))]})
(select-rule sub-trap-signed
  {:priority 0, :match (sub.trap ?x ?y), :type [signed xlen],
    :emit [(sub ?d ?x ?y) (slt ?t1 zero ?y) (slt ?t2 ?d ?x) (bne ?t1 ?t2 (trap T05))]})
(select-rule sub-trap-unsigned
  {:priority 0, :match (sub.trap ?x ?y), :type unsigned, :type-any [narrow xlen],
    :emit [(bltu ?x ?y (trap T05)) (sub ?d ?x ?y)]})
(select-rule sub-trap-word-signed
  {:priority 0, :match (sub.trap ?x ?y), :type [signed word],
    :emit [(sub ?t1 ?x ?y) (subw ?d ?x ?y) (bne ?t1 ?d (trap T05))]})
(select-rule sub-trap-word-unsigned
  {:priority 0, :match (sub.trap ?x ?y), :type [unsigned word],
    :emit [(bltu ?x ?y (trap T05)) (subw ?d ?x ?y)]})
(select-rule sub-trap-narrow-signed
  {:priority 0, :match (sub.trap ?x ?y), :type [signed narrow],
    :emit [(sub ?d ?x ?y) (slli ?t6 ?d ?shift) (srai ?t7 ?t6 ?shift) (bne ?t7 ?d (trap T05))]})
(select-rule mul-trap-signed-m
  {:priority 5, :requires m, :match (mul.trap ?x ?y), :type [signed xlen],
    :emit [(mul ?d ?x ?y) (mulh ?t1 ?x ?y) (srai ?t2 ?d ?xlen-1) (bne ?t1 ?t2 (trap T05))]})
(select-rule mul-trap-unsigned-m
  {:priority 5, :requires m, :match (mul.trap ?x ?y), :type [unsigned xlen],
    :emit [(mulhu ?t1 ?x ?y) (mul ?d ?x ?y) (bne ?t1 zero (trap T05))]})
(select-rule mul-trap-word-signed-m
  {:priority 5, :requires m, :match (mul.trap ?x ?y), :type [signed word],
    :emit [(mul ?t1 ?x ?y) (mulw ?d ?x ?y) (bne ?t1 ?d (trap T05))]})
(select-rule mul-trap-word-unsigned-m
  {:priority 5, :requires m, :match (mul.trap ?x ?y), :type [unsigned word],
    :emit
    [(slli ?t1 ?x 32) (srli ?t1 ?t1 32) (slli ?t2 ?y 32) (srli ?t2 ?t2 32) (mul ?t3 ?t1 ?t2)
      (srli ?t4 ?t3 32) (bne ?t4 zero (trap T05)) (addiw ?d ?t3 0)]})
(select-rule mul-trap-narrow-signed-m
  {:priority 5, :requires m, :match (mul.trap ?x ?y), :type [signed narrow],
    :emit [(mul ?d ?x ?y) (slli ?t6 ?d ?shift) (srai ?t7 ?t6 ?shift) (bne ?t7 ?d (trap T05))]})
(select-rule mul-trap-narrow-unsigned-m
  {:priority 5, :requires m, :match (mul.trap ?x ?y), :type [unsigned narrow],
    :emit [(mul ?d ?x ?y) (srli ?t6 ?d ?bits) (bne ?t6 zero (trap T05))]})
(select-rule mul-trap
  {:priority 0, :match (mul.trap ?x ?y), :type-any [word xlen],
    :emit (call ?mul-trap ((int ?x) (int ?y)) (int ?d))})
(select-rule mul-trap-narrow-signed
  {:priority 0, :match (mul.trap ?x ?y), :type [signed narrow],
    :emit
    [(call ?mul ((int ?x) (int ?y)) (int ?d)) (slli ?t6 ?d ?shift) (srai ?t7 ?t6 ?shift)
      (bne ?t7 ?d (trap T05))]})
(select-rule mul-trap-narrow-unsigned
  {:priority 0, :match (mul.trap ?x ?y), :type [unsigned narrow],
    :emit
    [(call ?mul ((int ?x) (int ?y)) (int ?d)) (srli ?t6 ?d ?bits) (bne ?t6 zero (trap T05))]})

(select-rule add-sat-signed
  {:priority 0, :match (add.sat ?x ?y), :type [signed xlen],
    :emit
    [(add ?d ?x ?y) (slt ?t1 ?y zero) (slt ?t2 ?d ?x) (beq ?t1 ?t2 ?l1) (srai ?t3 ?x ?xlen-1)
      (li ?t4 ?max) (xor ?d ?t3 ?t4) (label ?l1)]})
(select-rule add-sat-unsigned
  {:priority 0, :match (add.sat ?x ?y), :type [unsigned xlen],
    :emit [(add ?d ?x ?y) (bgeu ?d ?x ?l1) (addi ?d zero -1) (label ?l1)]})
(select-rule add-sat-small-signed
  {:priority 0, :match (add.sat ?x ?y), :type signed, :type-any [narrow word],
    :emit
    [(add ?d ?x ?y) (li ?t8 ?max) (bge ?t8 ?d ?l8) (addi ?d ?t8 0) (label ?l8) (li ?t9 ?min)
      (bge ?d ?t9 ?l9) (addi ?d ?t9 0) (label ?l9)]})
(select-rule add-sat-narrow-unsigned
  {:priority 0, :match (add.sat ?x ?y), :type [unsigned narrow],
    :emit [(add ?d ?x ?y) (li ?t8 ?max) (bgeu ?t8 ?d ?l8) (addi ?d ?t8 0) (label ?l8)]})
(select-rule add-sat-word-unsigned
  {:priority 0, :match (add.sat ?x ?y), :type [unsigned word],
    :emit
    [(slli ?t1 ?x 32) (srli ?t1 ?t1 32) (slli ?t2 ?y 32) (srli ?t2 ?t2 32) (add ?t3 ?t1 ?t2)
      (srli ?t4 ?t3 32) (beq ?t4 zero ?l1) (addi ?t3 zero -1) (label ?l1) (addiw ?d ?t3 0)]})
(select-rule sub-sat-signed
  {:priority 0, :match (sub.sat ?x ?y), :type [signed xlen],
    :emit
    [(sub ?d ?x ?y) (slt ?t1 zero ?y) (slt ?t2 ?d ?x) (beq ?t1 ?t2 ?l1) (srai ?t3 ?x ?xlen-1)
      (li ?t4 ?max) (xor ?d ?t3 ?t4) (label ?l1)]})
(select-rule sub-sat-unsigned
  {:priority 0, :match (sub.sat ?x ?y), :type unsigned, :type-any [narrow xlen],
    :emit [(sub ?d ?x ?y) (bgeu ?x ?y ?l1) (addi ?d zero 0) (label ?l1)]})
(select-rule sub-sat-word-unsigned
  {:priority 0, :match (sub.sat ?x ?y), :type [unsigned word],
    :emit [(subw ?d ?x ?y) (bgeu ?x ?y ?l1) (addi ?d zero 0) (label ?l1)]})
(select-rule sub-sat-small-signed
  {:priority 0, :match (sub.sat ?x ?y), :type signed, :type-any [narrow word],
    :emit
    [(sub ?d ?x ?y) (li ?t8 ?max) (bge ?t8 ?d ?l8) (addi ?d ?t8 0) (label ?l8) (li ?t9 ?min)
      (bge ?d ?t9 ?l9) (addi ?d ?t9 0) (label ?l9)]})
(select-rule mul-sat-signed-m
  {:priority 5, :requires m, :match (mul.sat ?x ?y), :type [signed xlen],
    :emit
    [(mul ?d ?x ?y) (mulh ?t1 ?x ?y) (srai ?t2 ?d ?xlen-1) (beq ?t1 ?t2 ?l1) (xor ?t3 ?x ?y)
      (srai ?t3 ?t3 ?xlen-1) (li ?t4 ?max) (xor ?d ?t3 ?t4) (label ?l1)]})
(select-rule mul-sat-unsigned-m
  {:priority 5, :requires m, :match (mul.sat ?x ?y), :type [unsigned xlen],
    :emit [(mulhu ?t1 ?x ?y) (mul ?d ?x ?y) (beq ?t1 zero ?l1) (addi ?d zero -1) (label ?l1)]})
(select-rule mul-sat-small-signed-m
  {:priority 5, :requires m, :match (mul.sat ?x ?y), :type signed, :type-any [narrow word],
    :emit
    [(mul ?d ?x ?y) (li ?t8 ?max) (bge ?t8 ?d ?l8) (addi ?d ?t8 0) (label ?l8) (li ?t9 ?min)
      (bge ?d ?t9 ?l9) (addi ?d ?t9 0) (label ?l9)]})
(select-rule mul-sat-narrow-unsigned-m
  {:priority 5, :requires m, :match (mul.sat ?x ?y), :type [unsigned narrow],
    :emit [(mul ?d ?x ?y) (li ?t8 ?max) (bgeu ?t8 ?d ?l8) (addi ?d ?t8 0) (label ?l8)]})
(select-rule mul-sat-word-unsigned-m
  {:priority 5, :requires m, :match (mul.sat ?x ?y), :type [unsigned word],
    :emit
    [(slli ?t1 ?x 32) (srli ?t1 ?t1 32) (slli ?t2 ?y 32) (srli ?t2 ?t2 32) (mul ?t3 ?t1 ?t2)
      (srli ?t4 ?t3 32) (beq ?t4 zero ?l1) (addi ?t3 zero -1) (label ?l1) (addiw ?d ?t3 0)]})
(select-rule mul-sat
  {:priority 0, :match (mul.sat ?x ?y), :type-any [word xlen],
    :emit (call ?mul-sat ((int ?x) (int ?y)) (int ?d))})
(select-rule mul-sat-narrow-signed
  {:priority 0, :match (mul.sat ?x ?y), :type [signed narrow],
    :emit
    [(call ?mul ((int ?x) (int ?y)) (int ?d)) (li ?t8 ?max) (bge ?t8 ?d ?l8) (addi ?d ?t8 0)
      (label ?l8) (li ?t9 ?min) (bge ?d ?t9 ?l9) (addi ?d ?t9 0) (label ?l9)]})
(select-rule mul-sat-narrow-unsigned
  {:priority 0, :match (mul.sat ?x ?y), :type [unsigned narrow],
    :emit
    [(call ?mul ((int ?x) (int ?y)) (int ?d)) (li ?t8 ?max) (bgeu ?t8 ?d ?l8) (addi ?d ?t8 0)
      (label ?l8)]})

(select-rule div-signed-m
  {:priority 5, :requires m, :match (div ?x ?y), :type [signed xlen],
    :emit [(beq ?y zero (trap T06)) (div ?d ?x ?y)]})
(select-rule div-signed-narrow-m
  {:priority 5, :requires m, :match (div ?x ?y), :type [signed narrow],
    :emit [(beq ?y zero (trap T06)) (div ?t3 ?x ?y) (normalize ?d ?t3)]})
(select-rule div-signed-word-m
  {:priority 5, :requires m, :match (div ?x ?y), :type [signed word],
    :emit [(beq ?y zero (trap T06)) (divw ?d ?x ?y)]})
(select-rule div-unsigned-m
  {:priority 5, :requires m, :match (div ?x ?y), :type unsigned, :type-any [narrow xlen],
    :emit [(beq ?y zero (trap T06)) (divu ?d ?x ?y)]})
(select-rule div-unsigned-word-m
  {:priority 5, :requires m, :match (div ?x ?y), :type [unsigned word],
    :emit [(beq ?y zero (trap T06)) (divuw ?d ?x ?y)]})
(select-rule div-signed
  {:priority 0, :match (div ?x ?y), :type signed,
    :emit
    [(beq ?y zero (trap T06)) (call ?div ((int ?x) (int ?y)) (int ?t3)) (normalize ?d ?t3)]})
(select-rule div-unsigned
  {:priority 0, :match (div ?x ?y), :type unsigned, :type-any [narrow xlen],
    :emit [(beq ?y zero (trap T06)) (call ?divu ((int ?x) (int ?y)) (int ?d))]})
(select-rule div-unsigned-word
  {:priority 0, :match (div ?x ?y), :type [unsigned word],
    :emit
    [(beq ?y zero (trap T06)) (slli ?t1 ?x 32) (srli ?t1 ?t1 32) (slli ?t2 ?y 32)
      (srli ?t2 ?t2 32) (call ?divu ((int ?t1) (int ?t2)) (int ?t3)) (addiw ?d ?t3 0)]})
(select-rule div-trap-signed-m
  {:priority 5, :requires m, :match (div.trap ?x ?y), :type [signed xlen],
    :emit
    [(beq ?y zero (trap T06)) (addi ?t1 zero -1) (bne ?y ?t1 ?l1) (li ?t2 ?min)
      (beq ?x ?t2 (trap T05)) (label ?l1) (div ?d ?x ?y)]})
(select-rule div-trap-signed-narrow-m
  {:priority 5, :requires m, :match (div.trap ?x ?y), :type [signed narrow],
    :emit
    [(beq ?y zero (trap T06)) (addi ?t1 zero -1) (bne ?y ?t1 ?l1) (li ?t2 ?min)
      (beq ?x ?t2 (trap T05)) (label ?l1) (div ?t3 ?x ?y) (normalize ?d ?t3)]})
(select-rule div-trap-signed-word-m
  {:priority 5, :requires m, :match (div.trap ?x ?y), :type [signed word],
    :emit
    [(beq ?y zero (trap T06)) (addi ?t1 zero -1) (bne ?y ?t1 ?l1) (li ?t2 ?min)
      (beq ?x ?t2 (trap T05)) (label ?l1) (divw ?d ?x ?y)]})
(select-rule div-trap-unsigned-m
  {:priority 5, :requires m, :match (div.trap ?x ?y), :type unsigned, :type-any [narrow xlen],
    :emit [(beq ?y zero (trap T06)) (divu ?d ?x ?y)]})
(select-rule div-trap-unsigned-word-m
  {:priority 5, :requires m, :match (div.trap ?x ?y), :type [unsigned word],
    :emit [(beq ?y zero (trap T06)) (divuw ?d ?x ?y)]})
(select-rule div-trap-signed
  {:priority 0, :match (div.trap ?x ?y), :type signed,
    :emit
    [(beq ?y zero (trap T06)) (addi ?t1 zero -1) (bne ?y ?t1 ?l1) (li ?t2 ?min)
      (beq ?x ?t2 (trap T05)) (label ?l1) (call ?div ((int ?x) (int ?y)) (int ?t3))
      (normalize ?d ?t3)]})
(select-rule div-trap-unsigned
  {:priority 0, :match (div.trap ?x ?y), :type unsigned, :type-any [narrow xlen],
    :emit [(beq ?y zero (trap T06)) (call ?divu ((int ?x) (int ?y)) (int ?d))]})
(select-rule div-trap-unsigned-word
  {:priority 0, :match (div.trap ?x ?y), :type [unsigned word],
    :emit
    [(beq ?y zero (trap T06)) (slli ?t1 ?x 32) (srli ?t1 ?t1 32) (slli ?t2 ?y 32)
      (srli ?t2 ?t2 32) (call ?divu ((int ?t1) (int ?t2)) (int ?t3)) (addiw ?d ?t3 0)]})
(select-rule rem-signed-m
  {:priority 5, :requires m, :match (rem ?x ?y), :type [signed xlen],
    :emit [(beq ?y zero (trap T06)) (rem ?d ?x ?y)]})
(select-rule rem-signed-narrow-m
  {:priority 5, :requires m, :match (rem ?x ?y), :type [signed narrow],
    :emit [(beq ?y zero (trap T06)) (rem ?t3 ?x ?y) (normalize ?d ?t3)]})
(select-rule rem-signed-word-m
  {:priority 5, :requires m, :match (rem ?x ?y), :type [signed word],
    :emit [(beq ?y zero (trap T06)) (remw ?d ?x ?y)]})
(select-rule rem-unsigned-m
  {:priority 5, :requires m, :match (rem ?x ?y), :type unsigned, :type-any [narrow xlen],
    :emit [(beq ?y zero (trap T06)) (remu ?d ?x ?y)]})
(select-rule rem-unsigned-word-m
  {:priority 5, :requires m, :match (rem ?x ?y), :type [unsigned word],
    :emit [(beq ?y zero (trap T06)) (remuw ?d ?x ?y)]})
(select-rule rem-signed
  {:priority 0, :match (rem ?x ?y), :type signed,
    :emit
    [(beq ?y zero (trap T06)) (call ?rem ((int ?x) (int ?y)) (int ?t3)) (normalize ?d ?t3)]})
(select-rule rem-unsigned
  {:priority 0, :match (rem ?x ?y), :type unsigned, :type-any [narrow xlen],
    :emit [(beq ?y zero (trap T06)) (call ?remu ((int ?x) (int ?y)) (int ?d))]})
(select-rule rem-unsigned-word
  {:priority 0, :match (rem ?x ?y), :type [unsigned word],
    :emit
    [(beq ?y zero (trap T06)) (slli ?t1 ?x 32) (srli ?t1 ?t1 32) (slli ?t2 ?y 32)
      (srli ?t2 ?t2 32) (call ?remu ((int ?t1) (int ?t2)) (int ?t3)) (addiw ?d ?t3 0)]})
(select-rule rem-trap-signed-m
  {:priority 5, :requires m, :match (rem.trap ?x ?y), :type [signed xlen],
    :emit [(beq ?y zero (trap T06)) (rem ?d ?x ?y)]})
(select-rule rem-trap-signed-narrow-m
  {:priority 5, :requires m, :match (rem.trap ?x ?y), :type [signed narrow],
    :emit [(beq ?y zero (trap T06)) (rem ?t3 ?x ?y) (normalize ?d ?t3)]})
(select-rule rem-trap-signed-word-m
  {:priority 5, :requires m, :match (rem.trap ?x ?y), :type [signed word],
    :emit [(beq ?y zero (trap T06)) (remw ?d ?x ?y)]})
(select-rule rem-trap-unsigned-m
  {:priority 5, :requires m, :match (rem.trap ?x ?y), :type unsigned, :type-any [narrow xlen],
    :emit [(beq ?y zero (trap T06)) (remu ?d ?x ?y)]})
(select-rule rem-trap-unsigned-word-m
  {:priority 5, :requires m, :match (rem.trap ?x ?y), :type [unsigned word],
    :emit [(beq ?y zero (trap T06)) (remuw ?d ?x ?y)]})
(select-rule rem-trap-signed
  {:priority 0, :match (rem.trap ?x ?y), :type signed,
    :emit
    [(beq ?y zero (trap T06)) (call ?rem ((int ?x) (int ?y)) (int ?t3)) (normalize ?d ?t3)]})
(select-rule rem-trap-unsigned
  {:priority 0, :match (rem.trap ?x ?y), :type unsigned, :type-any [narrow xlen],
    :emit [(beq ?y zero (trap T06)) (call ?remu ((int ?x) (int ?y)) (int ?d))]})
(select-rule rem-trap-unsigned-word
  {:priority 0, :match (rem.trap ?x ?y), :type [unsigned word],
    :emit
    [(beq ?y zero (trap T06)) (slli ?t1 ?x 32) (srli ?t1 ?t1 32) (slli ?t2 ?y 32)
      (srli ?t2 ?t2 32) (call ?remu ((int ?t1) (int ?t2)) (int ?t3)) (addiw ?d ?t3 0)]})

(select-rule shl-mask {:priority 0, :match (shl.mask ?x ?y), :type xlen, :emit (sll ?d ?x ?y)})
(select-rule shl-mask-word
  {:priority 0, :match (shl.mask ?x ?y), :type word, :emit (sllw ?d ?x ?y)})
(select-rule shl-mask-narrow
  {:priority 0, :match (shl.mask ?x ?y), :type narrow,
    :emit [(andi ?t5 ?y ?bits-1) (sll ?t1 ?x ?t5) (normalize ?d ?t1)]})
(select-rule shl-mask-imm
  {:priority 1, :match (shl.mask ?x ?y), :type xlen, :shift ?y, :emit (slli ?d ?x ?y)})
(select-rule shl-mask-word-imm
  {:priority 1, :match (shl.mask ?x ?y), :type word, :shift ?y, :emit (slliw ?d ?x ?y)})
(select-rule shr-mask {:priority 0, :match (shr.mask ?x ?y), :type xlen, :emit (srl ?d ?x ?y)})
(select-rule shr-mask-word
  {:priority 0, :match (shr.mask ?x ?y), :type word, :emit (srlw ?d ?x ?y)})
(select-rule shr-mask-narrow-unsigned
  {:priority 0, :match (shr.mask ?x ?y), :type [unsigned narrow],
    :emit [(andi ?t5 ?y ?bits-1) (srl ?d ?x ?t5)]})
(select-rule shr-mask-narrow-signed
  {:priority 0, :match (shr.mask ?x ?y), :type [signed narrow],
    :emit
    [(andi ?t5 ?y ?bits-1) (slli ?t2 ?x ?shift) (srli ?t2 ?t2 ?shift) (srl ?t3 ?t2 ?t5)
      (normalize ?d ?t3)]})
(select-rule sar-mask {:priority 0, :match (sar.mask ?x ?y), :type xlen, :emit (sra ?d ?x ?y)})
(select-rule sar-mask-word
  {:priority 0, :match (sar.mask ?x ?y), :type word, :emit (sraw ?d ?x ?y)})
(select-rule sar-mask-narrow-signed
  {:priority 0, :match (sar.mask ?x ?y), :type [signed narrow],
    :emit [(andi ?t5 ?y ?bits-1) (sra ?d ?x ?t5)]})
(select-rule sar-mask-narrow-unsigned
  {:priority 0, :match (sar.mask ?x ?y), :type [unsigned narrow],
    :emit
    [(andi ?t5 ?y ?bits-1) (slli ?t2 ?x ?shift) (srai ?t2 ?t2 ?shift) (sra ?t3 ?t2 ?t5)
      (normalize ?d ?t3)]})
(select-rule shl-trap-signed
  {:priority 0, :match (shl.trap ?x ?y), :type [signed xlen],
    :emit
    [(addi ?t9 zero ?bits) (bgeu ?y ?t9 (trap T05)) (sll ?d ?x ?y) (sra ?t1 ?d ?y)
      (bne ?t1 ?x (trap T05))]})
(select-rule shl-trap-unsigned
  {:priority 0, :match (shl.trap ?x ?y), :type [unsigned xlen],
    :emit
    [(addi ?t9 zero ?bits) (bgeu ?y ?t9 (trap T05)) (sll ?d ?x ?y) (srl ?t1 ?d ?y)
      (bne ?t1 ?x (trap T05))]})
(select-rule shl-trap-word-signed
  {:priority 0, :match (shl.trap ?x ?y), :type [signed word],
    :emit
    [(addi ?t9 zero ?bits) (bgeu ?y ?t9 (trap T05)) (sll ?t1 ?x ?y) (addiw ?d ?t1 0)
      (bne ?d ?t1 (trap T05))]})
(select-rule shl-trap-word-unsigned
  {:priority 0, :match (shl.trap ?x ?y), :type [unsigned word],
    :emit
    [(addi ?t9 zero ?bits) (bgeu ?y ?t9 (trap T05)) (slli ?t2 ?x 32) (srli ?t2 ?t2 32)
      (sll ?t3 ?t2 ?y) (srli ?t4 ?t3 32) (bne ?t4 zero (trap T05)) (addiw ?d ?t3 0)]})
(select-rule shl-trap-narrow-signed
  {:priority 0, :match (shl.trap ?x ?y), :type [signed narrow],
    :emit
    [(addi ?t9 zero ?bits) (bgeu ?y ?t9 (trap T05)) (sll ?d ?x ?y) (slli ?t6 ?d ?shift)
      (srai ?t7 ?t6 ?shift) (bne ?t7 ?d (trap T05))]})
(select-rule shl-trap-narrow-unsigned
  {:priority 0, :match (shl.trap ?x ?y), :type [unsigned narrow],
    :emit
    [(addi ?t9 zero ?bits) (bgeu ?y ?t9 (trap T05)) (sll ?d ?x ?y) (srli ?t6 ?d ?bits)
      (bne ?t6 zero (trap T05))]})
(select-rule shr-trap
  {:priority 0, :match (shr.trap ?x ?y), :type xlen,
    :emit [(addi ?t9 zero ?bits) (bgeu ?y ?t9 (trap T05)) (srl ?d ?x ?y)]})
(select-rule shr-trap-word
  {:priority 0, :match (shr.trap ?x ?y), :type word,
    :emit [(addi ?t9 zero ?bits) (bgeu ?y ?t9 (trap T05)) (srlw ?d ?x ?y)]})
(select-rule shr-trap-narrow-unsigned
  {:priority 0, :match (shr.trap ?x ?y), :type [unsigned narrow],
    :emit [(addi ?t9 zero ?bits) (bgeu ?y ?t9 (trap T05)) (srl ?d ?x ?y)]})
(select-rule shr-trap-narrow-signed
  {:priority 0, :match (shr.trap ?x ?y), :type [signed narrow],
    :emit
    [(addi ?t9 zero ?bits) (bgeu ?y ?t9 (trap T05)) (slli ?t2 ?x ?shift) (srli ?t2 ?t2 ?shift)
      (srl ?t3 ?t2 ?y) (normalize ?d ?t3)]})
(select-rule sar-trap
  {:priority 0, :match (sar.trap ?x ?y), :type xlen,
    :emit [(addi ?t9 zero ?bits) (bgeu ?y ?t9 (trap T05)) (sra ?d ?x ?y)]})
(select-rule sar-trap-word
  {:priority 0, :match (sar.trap ?x ?y), :type word,
    :emit [(addi ?t9 zero ?bits) (bgeu ?y ?t9 (trap T05)) (sraw ?d ?x ?y)]})
(select-rule sar-trap-narrow-signed
  {:priority 0, :match (sar.trap ?x ?y), :type [signed narrow],
    :emit [(addi ?t9 zero ?bits) (bgeu ?y ?t9 (trap T05)) (sra ?d ?x ?y)]})
(select-rule sar-trap-narrow-unsigned
  {:priority 0, :match (sar.trap ?x ?y), :type [unsigned narrow],
    :emit
    [(addi ?t9 zero ?bits) (bgeu ?y ?t9 (trap T05)) (slli ?t2 ?x ?shift) (srai ?t2 ?t2 ?shift)
      (sra ?t3 ?t2 ?y) (normalize ?d ?t3)]})
(select-rule shr-mask-imm
  {:priority 1, :match (shr.mask ?x ?y), :type xlen, :shift ?y, :emit (srli ?d ?x ?y)})
(select-rule shr-mask-word-imm
  {:priority 1, :match (shr.mask ?x ?y), :type word, :shift ?y, :emit (srliw ?d ?x ?y)})
(select-rule sar-mask-imm
  {:priority 1, :match (sar.mask ?x ?y), :type xlen, :shift ?y, :emit (srai ?d ?x ?y)})
(select-rule sar-mask-word-imm
  {:priority 1, :match (sar.mask ?x ?y), :type word, :shift ?y, :emit (sraiw ?d ?x ?y)})

(select-rule and {:priority 0, :match (and ?x ?y), :emit (and ?d ?x ?y)})
(select-rule and-imm
  {:priority 1, :match (and ?x ?y), :immediate [?y 12], :emit (andi ?d ?x ?y)})
(select-rule and-not-zbb
  {:priority 5, :requires zbb, :match (and ?x (not ?y)), :emit (andn ?d ?x ?y)})
(select-rule or-not-zbb
  {:priority 5, :requires zbb, :match (or ?x (not ?y)), :type-any [signed word xlen],
    :emit (orn ?d ?x ?y)})
(select-rule or {:priority 0, :match (or ?x ?y), :emit (or ?d ?x ?y)})
(select-rule or-imm {:priority 1, :match (or ?x ?y), :immediate [?y 12], :emit (ori ?d ?x ?y)})
(select-rule xor {:priority 0, :match (xor ?x ?y), :emit (xor ?d ?x ?y)})
(select-rule xor-imm
  {:priority 1, :match (xor ?x ?y), :immediate [?y 12], :emit (xori ?d ?x ?y)})
(select-rule not-bool {:priority 2, :match (not ?x), :type bool, :emit (xori ?d ?x 1)})
(select-rule not
  {:priority 0, :match (not ?x), :type-any [signed word xlen], :emit (xori ?d ?x -1)})
(select-rule not-narrow-unsigned
  {:priority 0, :match (not ?x), :type [unsigned narrow],
    :emit [(xori ?t1 ?x -1) (normalize ?d ?t1)]})

(select-rule eq {:priority 0, :match (eq ?x ?y), :emit [(xor ?t1 ?x ?y) (sltiu ?d ?t1 1)]})
(select-rule ne {:priority 0, :match (ne ?x ?y), :emit [(xor ?t1 ?x ?y) (sltu ?d zero ?t1)]})
(select-rule eq-zero {:priority 1, :match (eq ?x 0), :emit (sltiu ?d ?x 1)})
(select-rule ne-zero {:priority 1, :match (ne ?x 0), :emit (sltu ?d zero ?x)})
(select-rule lt-signed {:priority 1, :match (lt ?x ?y), :type signed, :emit (slt ?d ?x ?y)})
(select-rule lt {:priority 0, :match (lt ?x ?y), :emit (sltu ?d ?x ?y)})
(select-rule gt-signed {:priority 1, :match (gt ?x ?y), :type signed, :emit (slt ?d ?y ?x)})
(select-rule gt {:priority 0, :match (gt ?x ?y), :emit (sltu ?d ?y ?x)})
(select-rule le-signed
  {:priority 1, :match (le ?x ?y), :type signed, :emit [(slt ?t1 ?y ?x) (xori ?d ?t1 1)]})
(select-rule le {:priority 0, :match (le ?x ?y), :emit [(sltu ?t1 ?y ?x) (xori ?d ?t1 1)]})
(select-rule ge-signed
  {:priority 1, :match (ge ?x ?y), :type signed, :emit [(slt ?t1 ?x ?y) (xori ?d ?t1 1)]})
(select-rule ge {:priority 0, :match (ge ?x ?y), :emit [(sltu ?t1 ?x ?y) (xori ?d ?t1 1)]})

(select-rule cast {:priority 0, :match (cast ?x), :emit (rnormalize ?d ?x)})
(select-rule cast-wider
  {:priority 1, :match (cast ?x), :result wider,
    :emit [(value-source ?t1 ?x) (rnormalize ?d ?t1)]})
(select-rule cast-bits {:priority 0, :match (cast.bits ?x), :emit (rnormalize ?d ?x)})
(select-rule cast-sat-signed-both
  {:priority 2, :match (cast.sat ?x), :type signed, :result [needs-lo needs-hi],
    :emit
    [(addi ?d ?x 0) (li ?t1 ?rmax) (bge ?t1 ?d ?l1) (addi ?d ?t1 0) (label ?l1) (li ?t2 ?rmin)
      (bge ?d ?t2 ?l2) (addi ?d ?t2 0) (label ?l2) (rnormalize ?d ?d)]})
(select-rule cast-sat-signed-lo
  {:priority 1, :match (cast.sat ?x), :type signed, :result needs-lo,
    :emit
    [(addi ?d ?x 0) (li ?t2 ?rmin) (bge ?d ?t2 ?l2) (addi ?d ?t2 0) (label ?l2)
      (rnormalize ?d ?d)]})
(select-rule cast-sat-unsigned-hi
  {:priority 1, :match (cast.sat ?x), :type unsigned, :result needs-hi,
    :emit
    [(addi ?d ?x 0) (li ?t1 ?rmax) (bgeu ?t1 ?d ?l1) (addi ?d ?t1 0) (label ?l1)
      (rnormalize ?d ?d)]})
(select-rule cast-sat
  {:priority 0, :match (cast.sat ?x), :emit [(value-source ?t1 ?x) (rnormalize ?d ?t1)]})
(select-rule cast-trap-signed-both
  {:priority 2, :match (cast.trap ?x), :type signed, :result [needs-lo needs-hi],
    :emit
    [(li ?t1 ?rmax) (blt ?t1 ?x (trap T05)) (li ?t2 ?rmin) (blt ?x ?t2 (trap T05))
      (rnormalize ?d ?x)]})
(select-rule cast-trap-signed-lo
  {:priority 1, :match (cast.trap ?x), :type signed, :result needs-lo,
    :emit [(li ?t2 ?rmin) (blt ?x ?t2 (trap T05)) (rnormalize ?d ?x)]})
(select-rule cast-trap-unsigned-hi
  {:priority 1, :match (cast.trap ?x), :type unsigned, :result needs-hi,
    :emit [(li ?t1 ?rmax) (bltu ?t1 ?x (trap T05)) (rnormalize ?d ?x)]})
(select-rule cast-trap
  {:priority 0, :match (cast.trap ?x), :emit [(value-source ?t1 ?x) (rnormalize ?d ?t1)]})

(select-rule load-b8-signed
  {:priority 0, :match (load ?a), :type [b8 signed], :emit (lb ?d ?a)})
(select-rule store-b8-signed
  {:priority 0, :match (store ?a ?v), :type [b8 signed], :emit (sb ?v ?a)})
(select-rule load-b8-unsigned
  {:priority 0, :match (load ?a), :type [b8 unsigned], :emit (lbu ?d ?a)})
(select-rule store-b8-unsigned
  {:priority 0, :match (store ?a ?v), :type [b8 unsigned], :emit (sb ?v ?a)})
(select-rule load-b16-signed
  {:priority 0, :match (load ?a), :type [b16 signed], :emit (lh ?d ?a)})
(select-rule store-b16-signed
  {:priority 0, :match (store ?a ?v), :type [b16 signed], :emit (sh ?v ?a)})
(select-rule load-b16-unsigned
  {:priority 0, :match (load ?a), :type [b16 unsigned], :emit (lhu ?d ?a)})
(select-rule store-b16-unsigned
  {:priority 0, :match (store ?a ?v), :type [b16 unsigned], :emit (sh ?v ?a)})
(select-rule load-b32 {:priority 0, :match (load ?a), :type b32, :emit (lw ?d ?a)})
(select-rule store-b32 {:priority 0, :match (store ?a ?v), :type b32, :emit (sw ?v ?a)})
(select-rule load-b64 {:priority 0, :match (load ?a), :type b64, :emit (ld ?d ?a)})
(select-rule store-b64 {:priority 0, :match (store ?a ?v), :type b64, :emit (sd ?v ?a)})
