;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(select-rule fadd-trap
  {:priority 0, :match (add.trap ?x ?y), :type [float any-width],
    :emit (call __add?f3 ((arg ?x) (arg ?y)) (arg ?d))})
(select-rule fadd-wrap
  {:priority 0, :match (add.wrap ?x ?y), :type [float any-width],
    :emit (call __add?f3 ((arg ?x) (arg ?y)) (arg ?d))})
(select-rule fadd-sat
  {:priority 0, :match (add.sat ?x ?y), :type [float any-width],
    :emit (call __add?f3 ((arg ?x) (arg ?y)) (arg ?d))})
(select-rule fsub-trap
  {:priority 0, :match (sub.trap ?x ?y), :type [float any-width],
    :emit (call __sub?f3 ((arg ?x) (arg ?y)) (arg ?d))})
(select-rule fsub-wrap
  {:priority 0, :match (sub.wrap ?x ?y), :type [float any-width],
    :emit (call __sub?f3 ((arg ?x) (arg ?y)) (arg ?d))})
(select-rule fsub-sat
  {:priority 0, :match (sub.sat ?x ?y), :type [float any-width],
    :emit (call __sub?f3 ((arg ?x) (arg ?y)) (arg ?d))})
(select-rule fmul-trap
  {:priority 0, :match (mul.trap ?x ?y), :type [float any-width],
    :emit (call __mul?f3 ((arg ?x) (arg ?y)) (arg ?d))})
(select-rule fmul-wrap
  {:priority 0, :match (mul.wrap ?x ?y), :type [float any-width],
    :emit (call __mul?f3 ((arg ?x) (arg ?y)) (arg ?d))})
(select-rule fmul-sat
  {:priority 0, :match (mul.sat ?x ?y), :type [float any-width],
    :emit (call __mul?f3 ((arg ?x) (arg ?y)) (arg ?d))})
(select-rule fdiv
  {:priority 0, :match (div ?x ?y), :type [float any-width],
    :emit (call __div?f3 ((arg ?x) (arg ?y)) (arg ?d))})

(select-rule feq
  {:priority 2, :match (eq ?x ?y), :type [float any-width],
    :emit [(call __eq?f2 ((arg ?x) (arg ?y)) (int ?d)) (sltiu ?d ?d 1)]})
(select-rule fne
  {:priority 2, :match (ne ?x ?y), :type [float any-width],
    :emit [(call __ne?f2 ((arg ?x) (arg ?y)) (int ?d)) (sltu ?d zero ?d)]})
(select-rule flt
  {:priority 2, :match (lt ?x ?y), :type [float any-width],
    :emit [(call __lt?f2 ((arg ?x) (arg ?y)) (int ?d)) (slt ?d ?d zero)]})
(select-rule fle
  {:priority 2, :match (le ?x ?y), :type [float any-width],
    :emit [(call __le?f2 ((arg ?x) (arg ?y)) (int ?d)) (slti ?d ?d 1)]})
(select-rule fgt
  {:priority 2, :match (gt ?x ?y), :type [float any-width],
    :emit [(call __gt?f2 ((arg ?x) (arg ?y)) (int ?d)) (slt ?d zero ?d)]})
(select-rule fge
  {:priority 2, :match (ge ?x ?y), :type [float any-width],
    :emit [(call __ge?f2 ((arg ?x) (arg ?y)) (int ?d)) (addi ?t2 zero -1) (slt ?d ?t2 ?d)]})

(select-rule f2i-trap
  {:priority 0, :match (cast.trap ?x), :type [float any-width],
    :emit
    [(lit ?t1 ?lo) (call __ge?f2 ((arg ?x) (arg ?t1)) (int ?t2)) (blt ?t2 zero (trap T05))
      (lit ?t3 ?hi) (call __lt?f2 ((arg ?x) (arg ?t3)) (int ?t4)) (bge ?t4 zero (trap T05))
      (call ?fix ((arg ?x)) (arg ?d)) (rnormalize ?d ?d)]})
(select-rule f2i-trap-gt
  {:priority 1, :match (cast.trap ?x), :type [float any-width], :result gt-bound,
    :emit
    [(lit ?t1 ?lo) (call __gt?f2 ((arg ?x) (arg ?t1)) (int ?t2)) (bge zero ?t2 (trap T05))
      (lit ?t3 ?hi) (call __lt?f2 ((arg ?x) (arg ?t3)) (int ?t4)) (bge ?t4 zero (trap T05))
      (call ?fix ((arg ?x)) (arg ?d)) (rnormalize ?d ?d)]})
(select-rule f2i-sat
  {:priority 0, :match (cast ?x), :type [float any-width],
    :emit
    [(lit ?d 0) (call __unord?f2 ((arg ?x) (arg ?x)) (int ?t1)) (bne ?t1 zero ?l3)
      (lit ?d ?rmin) (lit ?t2 ?rmin-f) (call __ge?f2 ((arg ?x) (arg ?t2)) (int ?t3))
      (blt ?t3 zero ?l3) (lit ?d ?rmax) (lit ?t4 ?hi)
      (call __lt?f2 ((arg ?x) (arg ?t4)) (int ?t5)) (bge ?t5 zero ?l3)
      (call ?fix ((arg ?x)) (arg ?d)) (label ?l3) (rnormalize ?d ?d)]})
(select-rule i2f
  {:priority 0, :match (cast ?x), :result [float any-width],
    :emit (call ?float ((arg ?x)) (arg ?d))})
(select-rule cast-f2f-same
  {:priority 3, :match (cast ?x), :type [float b32 any-width], :result [float b32 any-width],
    :emit (rnormalize ?d ?x)})
(select-rule cast-f2f-same-d
  {:priority 3, :match (cast ?x), :type [float b64 any-width], :result [float b64 any-width],
    :emit (value-source ?d ?x)})
(select-rule cast-f2f-extend
  {:priority 3, :match (cast ?x), :type [float b32 any-width], :result [float b64 any-width],
    :emit (call __extendsfdf2 ((arg ?x)) (arg ?d))})
(select-rule cast-f2f-truncate
  {:priority 3, :match (cast ?x), :type [float b64 any-width], :result [float b32 any-width],
    :emit (call __truncdfsf2 ((arg ?x)) (arg ?d))})
(select-rule cast-f2f-extend-hw
  {:priority 4, :requires d, :match (cast ?x), :type [float b32 any-width],
    :result [float b64 any-width], :emit [(fload ft0 ?x) (fcvt.d.s ft0 ft0 0) (fstore ?d ft0)]})
(select-rule cast-f2f-truncate-hw
  {:priority 4, :requires d, :match (cast ?x), :type [float b64 any-width],
    :result [float b32 any-width], :emit [(fload ft0 ?x) (fcvt.s.d ft0 ft0 0) (fstore ?d ft0)]})

(select-rule fadd-trap-hw-s
  {:priority 2, :requires f, :match (add.trap ?x ?y), :type [float b32 any-width],
    :emit [(fload ft0 ?x) (fload ft1 ?y) (fadd.s ft0 ft0 ft1 0) (fstore ?d ft0)]})
(select-rule fadd-wrap-hw-s
  {:priority 2, :requires f, :match (add.wrap ?x ?y), :type [float b32 any-width],
    :emit [(fload ft0 ?x) (fload ft1 ?y) (fadd.s ft0 ft0 ft1 0) (fstore ?d ft0)]})
(select-rule fadd-sat-hw-s
  {:priority 2, :requires f, :match (add.sat ?x ?y), :type [float b32 any-width],
    :emit [(fload ft0 ?x) (fload ft1 ?y) (fadd.s ft0 ft0 ft1 0) (fstore ?d ft0)]})
(select-rule fsub-trap-hw-s
  {:priority 2, :requires f, :match (sub.trap ?x ?y), :type [float b32 any-width],
    :emit [(fload ft0 ?x) (fload ft1 ?y) (fsub.s ft0 ft0 ft1 0) (fstore ?d ft0)]})
(select-rule fsub-wrap-hw-s
  {:priority 2, :requires f, :match (sub.wrap ?x ?y), :type [float b32 any-width],
    :emit [(fload ft0 ?x) (fload ft1 ?y) (fsub.s ft0 ft0 ft1 0) (fstore ?d ft0)]})
(select-rule fsub-sat-hw-s
  {:priority 2, :requires f, :match (sub.sat ?x ?y), :type [float b32 any-width],
    :emit [(fload ft0 ?x) (fload ft1 ?y) (fsub.s ft0 ft0 ft1 0) (fstore ?d ft0)]})
(select-rule fmul-trap-hw-s
  {:priority 2, :requires f, :match (mul.trap ?x ?y), :type [float b32 any-width],
    :emit [(fload ft0 ?x) (fload ft1 ?y) (fmul.s ft0 ft0 ft1 0) (fstore ?d ft0)]})
(select-rule fmul-wrap-hw-s
  {:priority 2, :requires f, :match (mul.wrap ?x ?y), :type [float b32 any-width],
    :emit [(fload ft0 ?x) (fload ft1 ?y) (fmul.s ft0 ft0 ft1 0) (fstore ?d ft0)]})
(select-rule fmul-sat-hw-s
  {:priority 2, :requires f, :match (mul.sat ?x ?y), :type [float b32 any-width],
    :emit [(fload ft0 ?x) (fload ft1 ?y) (fmul.s ft0 ft0 ft1 0) (fstore ?d ft0)]})
(select-rule fdiv-hw-s
  {:priority 2, :requires f, :match (div ?x ?y), :type [float b32 any-width],
    :emit [(fload ft0 ?x) (fload ft1 ?y) (fdiv.s ft0 ft0 ft1 0) (fstore ?d ft0)]})
(select-rule feq-hw-s
  {:priority 3, :requires f, :match (eq ?x ?y), :type [float b32 any-width],
    :emit [(fload ft0 ?x) (fload ft1 ?y) (feq.s ?d ft0 ft1)]})
(select-rule fne-hw-s
  {:priority 3, :requires f, :match (ne ?x ?y), :type [float b32 any-width],
    :emit [(fload ft0 ?x) (fload ft1 ?y) (feq.s ?d ft0 ft1) (xori ?d ?d 1)]})
(select-rule flt-hw-s
  {:priority 3, :requires f, :match (lt ?x ?y), :type [float b32 any-width],
    :emit [(fload ft0 ?x) (fload ft1 ?y) (flt.s ?d ft0 ft1)]})
(select-rule fle-hw-s
  {:priority 3, :requires f, :match (le ?x ?y), :type [float b32 any-width],
    :emit [(fload ft0 ?x) (fload ft1 ?y) (fle.s ?d ft0 ft1)]})
(select-rule fgt-hw-s
  {:priority 3, :requires f, :match (gt ?x ?y), :type [float b32 any-width],
    :emit [(fload ft0 ?x) (fload ft1 ?y) (flt.s ?d ft1 ft0)]})
(select-rule fge-hw-s
  {:priority 3, :requires f, :match (ge ?x ?y), :type [float b32 any-width],
    :emit [(fload ft0 ?x) (fload ft1 ?y) (fle.s ?d ft1 ft0)]})
(select-rule f2i-trap-gt-rv64-w-narrow-s
  {:priority 3, :requires (and f rv64), :match (cast.trap ?x), :type [float b32 any-width],
    :result [signed narrow gt-bound],
    :emit
    [(fload ft0 ?x) (lit ?t1 ?lo) (fload ft1 ?t1) (flt.s ?t2 ft1 ft0) (beq ?t2 zero (trap T05))
      (lit ?t3 ?hi) (fload ft1 ?t3) (flt.s ?t4 ft0 ft1) (beq ?t4 zero (trap T05))
      (fcvt.w.s ?d ft0 1) (rnormalize ?d ?d)]})
(select-rule f2i-sat-rv64-w-narrow-s
  {:priority 2, :requires (and f rv64), :match (cast ?x), :type [float b32 any-width],
    :result [signed narrow],
    :emit
    [(lit ?d 0) (fload ft0 ?x) (feq.s ?t1 ft0 ft0) (beq ?t1 zero ?l3) (lit ?d ?rmin)
      (lit ?t2 ?rmin-f) (fload ft1 ?t2) (fle.s ?t3 ft1 ft0) (beq ?t3 zero ?l3) (lit ?d ?rmax)
      (lit ?t4 ?hi) (fload ft1 ?t4) (flt.s ?t5 ft0 ft1) (beq ?t5 zero ?l3) (fcvt.w.s ?d ft0 1)
      (label ?l3) (rnormalize ?d ?d)]})
(select-rule f2i-trap-rv64-w-word-s
  {:priority 2, :requires (and f rv64), :match (cast.trap ?x), :type [float b32 any-width],
    :result [signed word],
    :emit
    [(fload ft0 ?x) (lit ?t1 ?lo) (fload ft1 ?t1) (fle.s ?t2 ft1 ft0) (beq ?t2 zero (trap T05))
      (lit ?t3 ?hi) (fload ft1 ?t3) (flt.s ?t4 ft0 ft1) (beq ?t4 zero (trap T05))
      (fcvt.w.s ?d ft0 1) (rnormalize ?d ?d)]})
(select-rule f2i-sat-rv64-w-word-s
  {:priority 2, :requires (and f rv64), :match (cast ?x), :type [float b32 any-width],
    :result [signed word],
    :emit
    [(lit ?d 0) (fload ft0 ?x) (feq.s ?t1 ft0 ft0) (beq ?t1 zero ?l3) (lit ?d ?rmin)
      (lit ?t2 ?rmin-f) (fload ft1 ?t2) (fle.s ?t3 ft1 ft0) (beq ?t3 zero ?l3) (lit ?d ?rmax)
      (lit ?t4 ?hi) (fload ft1 ?t4) (flt.s ?t5 ft0 ft1) (beq ?t5 zero ?l3) (fcvt.w.s ?d ft0 1)
      (label ?l3) (rnormalize ?d ?d)]})
(select-rule f2i-trap-rv64-l-xlen-s
  {:priority 2, :requires (and f rv64), :match (cast.trap ?x), :type [float b32 any-width],
    :result [signed xlen],
    :emit
    [(fload ft0 ?x) (lit ?t1 ?lo) (fload ft1 ?t1) (fle.s ?t2 ft1 ft0) (beq ?t2 zero (trap T05))
      (lit ?t3 ?hi) (fload ft1 ?t3) (flt.s ?t4 ft0 ft1) (beq ?t4 zero (trap T05))
      (fcvt.l.s ?d ft0 1) (rnormalize ?d ?d)]})
(select-rule f2i-sat-rv64-l-xlen-s
  {:priority 2, :requires (and f rv64), :match (cast ?x), :type [float b32 any-width],
    :result [signed xlen],
    :emit
    [(lit ?d 0) (fload ft0 ?x) (feq.s ?t1 ft0 ft0) (beq ?t1 zero ?l3) (lit ?d ?rmin)
      (lit ?t2 ?rmin-f) (fload ft1 ?t2) (fle.s ?t3 ft1 ft0) (beq ?t3 zero ?l3) (lit ?d ?rmax)
      (lit ?t4 ?hi) (fload ft1 ?t4) (flt.s ?t5 ft0 ft1) (beq ?t5 zero ?l3) (fcvt.l.s ?d ft0 1)
      (label ?l3) (rnormalize ?d ?d)]})
(select-rule f2i-trap-gt-rv64-wu-narrow-s
  {:priority 3, :requires (and f rv64), :match (cast.trap ?x), :type [float b32 any-width],
    :result [unsigned narrow gt-bound],
    :emit
    [(fload ft0 ?x) (lit ?t1 ?lo) (fload ft1 ?t1) (flt.s ?t2 ft1 ft0) (beq ?t2 zero (trap T05))
      (lit ?t3 ?hi) (fload ft1 ?t3) (flt.s ?t4 ft0 ft1) (beq ?t4 zero (trap T05))
      (fcvt.wu.s ?d ft0 1) (rnormalize ?d ?d)]})
(select-rule f2i-sat-rv64-wu-narrow-s
  {:priority 2, :requires (and f rv64), :match (cast ?x), :type [float b32 any-width],
    :result [unsigned narrow],
    :emit
    [(lit ?d 0) (fload ft0 ?x) (feq.s ?t1 ft0 ft0) (beq ?t1 zero ?l3) (lit ?d ?rmin)
      (lit ?t2 ?rmin-f) (fload ft1 ?t2) (fle.s ?t3 ft1 ft0) (beq ?t3 zero ?l3) (lit ?d ?rmax)
      (lit ?t4 ?hi) (fload ft1 ?t4) (flt.s ?t5 ft0 ft1) (beq ?t5 zero ?l3) (fcvt.wu.s ?d ft0 1)
      (label ?l3) (rnormalize ?d ?d)]})
(select-rule f2i-trap-rv64-wu-word-s
  {:priority 2, :requires (and f rv64), :match (cast.trap ?x), :type [float b32 any-width],
    :result [unsigned word],
    :emit
    [(fload ft0 ?x) (lit ?t1 ?lo) (fload ft1 ?t1) (fle.s ?t2 ft1 ft0) (beq ?t2 zero (trap T05))
      (lit ?t3 ?hi) (fload ft1 ?t3) (flt.s ?t4 ft0 ft1) (beq ?t4 zero (trap T05))
      (fcvt.wu.s ?d ft0 1) (rnormalize ?d ?d)]})
(select-rule f2i-trap-gt-rv64-wu-word-s
  {:priority 3, :requires (and f rv64), :match (cast.trap ?x), :type [float b32 any-width],
    :result [unsigned word gt-bound],
    :emit
    [(fload ft0 ?x) (lit ?t1 ?lo) (fload ft1 ?t1) (flt.s ?t2 ft1 ft0) (beq ?t2 zero (trap T05))
      (lit ?t3 ?hi) (fload ft1 ?t3) (flt.s ?t4 ft0 ft1) (beq ?t4 zero (trap T05))
      (fcvt.wu.s ?d ft0 1) (rnormalize ?d ?d)]})
(select-rule f2i-sat-rv64-wu-word-s
  {:priority 2, :requires (and f rv64), :match (cast ?x), :type [float b32 any-width],
    :result [unsigned word],
    :emit
    [(lit ?d 0) (fload ft0 ?x) (feq.s ?t1 ft0 ft0) (beq ?t1 zero ?l3) (lit ?d ?rmin)
      (lit ?t2 ?rmin-f) (fload ft1 ?t2) (fle.s ?t3 ft1 ft0) (beq ?t3 zero ?l3) (lit ?d ?rmax)
      (lit ?t4 ?hi) (fload ft1 ?t4) (flt.s ?t5 ft0 ft1) (beq ?t5 zero ?l3) (fcvt.wu.s ?d ft0 1)
      (label ?l3) (rnormalize ?d ?d)]})
(select-rule f2i-trap-gt-rv64-lu-xlen-s
  {:priority 3, :requires (and f rv64), :match (cast.trap ?x), :type [float b32 any-width],
    :result [unsigned xlen gt-bound],
    :emit
    [(fload ft0 ?x) (lit ?t1 ?lo) (fload ft1 ?t1) (flt.s ?t2 ft1 ft0) (beq ?t2 zero (trap T05))
      (lit ?t3 ?hi) (fload ft1 ?t3) (flt.s ?t4 ft0 ft1) (beq ?t4 zero (trap T05))
      (fcvt.lu.s ?d ft0 1) (rnormalize ?d ?d)]})
(select-rule f2i-sat-rv64-lu-xlen-s
  {:priority 2, :requires (and f rv64), :match (cast ?x), :type [float b32 any-width],
    :result [unsigned xlen],
    :emit
    [(lit ?d 0) (fload ft0 ?x) (feq.s ?t1 ft0 ft0) (beq ?t1 zero ?l3) (lit ?d ?rmin)
      (lit ?t2 ?rmin-f) (fload ft1 ?t2) (fle.s ?t3 ft1 ft0) (beq ?t3 zero ?l3) (lit ?d ?rmax)
      (lit ?t4 ?hi) (fload ft1 ?t4) (flt.s ?t5 ft0 ft1) (beq ?t5 zero ?l3) (fcvt.lu.s ?d ft0 1)
      (label ?l3) (rnormalize ?d ?d)]})
(select-rule f2i-trap-gt-rv32-w-narrow-s
  {:priority 3, :requires (and f rv32), :match (cast.trap ?x), :type [float b32 any-width],
    :result [signed narrow gt-bound],
    :emit
    [(fload ft0 ?x) (lit ?t1 ?lo) (fload ft1 ?t1) (flt.s ?t2 ft1 ft0) (beq ?t2 zero (trap T05))
      (lit ?t3 ?hi) (fload ft1 ?t3) (flt.s ?t4 ft0 ft1) (beq ?t4 zero (trap T05))
      (fcvt.w.s ?d ft0 1) (rnormalize ?d ?d)]})
(select-rule f2i-sat-rv32-w-narrow-s
  {:priority 2, :requires (and f rv32), :match (cast ?x), :type [float b32 any-width],
    :result [signed narrow],
    :emit
    [(lit ?d 0) (fload ft0 ?x) (feq.s ?t1 ft0 ft0) (beq ?t1 zero ?l3) (lit ?d ?rmin)
      (lit ?t2 ?rmin-f) (fload ft1 ?t2) (fle.s ?t3 ft1 ft0) (beq ?t3 zero ?l3) (lit ?d ?rmax)
      (lit ?t4 ?hi) (fload ft1 ?t4) (flt.s ?t5 ft0 ft1) (beq ?t5 zero ?l3) (fcvt.w.s ?d ft0 1)
      (label ?l3) (rnormalize ?d ?d)]})
(select-rule f2i-trap-rv32-w-xlen-s
  {:priority 2, :requires (and f rv32), :match (cast.trap ?x), :type [float b32 any-width],
    :result [signed xlen],
    :emit
    [(fload ft0 ?x) (lit ?t1 ?lo) (fload ft1 ?t1) (fle.s ?t2 ft1 ft0) (beq ?t2 zero (trap T05))
      (lit ?t3 ?hi) (fload ft1 ?t3) (flt.s ?t4 ft0 ft1) (beq ?t4 zero (trap T05))
      (fcvt.w.s ?d ft0 1) (rnormalize ?d ?d)]})
(select-rule f2i-sat-rv32-w-xlen-s
  {:priority 2, :requires (and f rv32), :match (cast ?x), :type [float b32 any-width],
    :result [signed xlen],
    :emit
    [(lit ?d 0) (fload ft0 ?x) (feq.s ?t1 ft0 ft0) (beq ?t1 zero ?l3) (lit ?d ?rmin)
      (lit ?t2 ?rmin-f) (fload ft1 ?t2) (fle.s ?t3 ft1 ft0) (beq ?t3 zero ?l3) (lit ?d ?rmax)
      (lit ?t4 ?hi) (fload ft1 ?t4) (flt.s ?t5 ft0 ft1) (beq ?t5 zero ?l3) (fcvt.w.s ?d ft0 1)
      (label ?l3) (rnormalize ?d ?d)]})
(select-rule f2i-trap-gt-rv32-wu-narrow-s
  {:priority 3, :requires (and f rv32), :match (cast.trap ?x), :type [float b32 any-width],
    :result [unsigned narrow gt-bound],
    :emit
    [(fload ft0 ?x) (lit ?t1 ?lo) (fload ft1 ?t1) (flt.s ?t2 ft1 ft0) (beq ?t2 zero (trap T05))
      (lit ?t3 ?hi) (fload ft1 ?t3) (flt.s ?t4 ft0 ft1) (beq ?t4 zero (trap T05))
      (fcvt.wu.s ?d ft0 1) (rnormalize ?d ?d)]})
(select-rule f2i-sat-rv32-wu-narrow-s
  {:priority 2, :requires (and f rv32), :match (cast ?x), :type [float b32 any-width],
    :result [unsigned narrow],
    :emit
    [(lit ?d 0) (fload ft0 ?x) (feq.s ?t1 ft0 ft0) (beq ?t1 zero ?l3) (lit ?d ?rmin)
      (lit ?t2 ?rmin-f) (fload ft1 ?t2) (fle.s ?t3 ft1 ft0) (beq ?t3 zero ?l3) (lit ?d ?rmax)
      (lit ?t4 ?hi) (fload ft1 ?t4) (flt.s ?t5 ft0 ft1) (beq ?t5 zero ?l3) (fcvt.wu.s ?d ft0 1)
      (label ?l3) (rnormalize ?d ?d)]})
(select-rule f2i-trap-rv32-wu-xlen-s
  {:priority 2, :requires (and f rv32), :match (cast.trap ?x), :type [float b32 any-width],
    :result [unsigned xlen],
    :emit
    [(fload ft0 ?x) (lit ?t1 ?lo) (fload ft1 ?t1) (fle.s ?t2 ft1 ft0) (beq ?t2 zero (trap T05))
      (lit ?t3 ?hi) (fload ft1 ?t3) (flt.s ?t4 ft0 ft1) (beq ?t4 zero (trap T05))
      (fcvt.wu.s ?d ft0 1) (rnormalize ?d ?d)]})
(select-rule f2i-trap-gt-rv32-wu-xlen-s
  {:priority 3, :requires (and f rv32), :match (cast.trap ?x), :type [float b32 any-width],
    :result [unsigned xlen gt-bound],
    :emit
    [(fload ft0 ?x) (lit ?t1 ?lo) (fload ft1 ?t1) (flt.s ?t2 ft1 ft0) (beq ?t2 zero (trap T05))
      (lit ?t3 ?hi) (fload ft1 ?t3) (flt.s ?t4 ft0 ft1) (beq ?t4 zero (trap T05))
      (fcvt.wu.s ?d ft0 1) (rnormalize ?d ?d)]})
(select-rule f2i-sat-rv32-wu-xlen-s
  {:priority 2, :requires (and f rv32), :match (cast ?x), :type [float b32 any-width],
    :result [unsigned xlen],
    :emit
    [(lit ?d 0) (fload ft0 ?x) (feq.s ?t1 ft0 ft0) (beq ?t1 zero ?l3) (lit ?d ?rmin)
      (lit ?t2 ?rmin-f) (fload ft1 ?t2) (fle.s ?t3 ft1 ft0) (beq ?t3 zero ?l3) (lit ?d ?rmax)
      (lit ?t4 ?hi) (fload ft1 ?t4) (flt.s ?t5 ft0 ft1) (beq ?t5 zero ?l3) (fcvt.wu.s ?d ft0 1)
      (label ?l3) (rnormalize ?d ?d)]})
(select-rule f2i-trap-wide-s
  {:priority 2, :requires f, :match (cast.trap ?x), :type [float b32 any-width], :result wide,
    :emit
    [(fload ft0 ?x) (lit ?t1 ?lo) (fload ft1 ?t1) (fle.s ?t2 ft1 ft0) (beq ?t2 zero (trap T05))
      (lit ?t3 ?hi) (fload ft1 ?t3) (flt.s ?t4 ft0 ft1) (beq ?t4 zero (trap T05))
      (call ?fix ((arg ?x)) (arg ?d)) (rnormalize ?d ?d)]})
(select-rule f2i-trap-gt-wide-s
  {:priority 3, :requires f, :match (cast.trap ?x), :type [float b32 any-width],
    :result [wide gt-bound],
    :emit
    [(fload ft0 ?x) (lit ?t1 ?lo) (fload ft1 ?t1) (flt.s ?t2 ft1 ft0) (beq ?t2 zero (trap T05))
      (lit ?t3 ?hi) (fload ft1 ?t3) (flt.s ?t4 ft0 ft1) (beq ?t4 zero (trap T05))
      (call ?fix ((arg ?x)) (arg ?d)) (rnormalize ?d ?d)]})
(select-rule f2i-sat-wide-s
  {:priority 2, :requires f, :match (cast ?x), :type [float b32 any-width], :result wide,
    :emit
    [(lit ?d 0) (fload ft0 ?x) (feq.s ?t1 ft0 ft0) (beq ?t1 zero ?l3) (lit ?d ?rmin)
      (lit ?t2 ?rmin-f) (fload ft1 ?t2) (fle.s ?t3 ft1 ft0) (beq ?t3 zero ?l3) (lit ?d ?rmax)
      (lit ?t4 ?hi) (fload ft1 ?t4) (flt.s ?t5 ft0 ft1) (beq ?t5 zero ?l3)
      (call ?fix ((arg ?x)) (arg ?d)) (label ?l3) (rnormalize ?d ?d)]})
(select-rule fadd-trap-hw-d
  {:priority 2, :requires d, :match (add.trap ?x ?y), :type [float b64 any-width],
    :emit [(fload ft0 ?x) (fload ft1 ?y) (fadd.d ft0 ft0 ft1 0) (fstore ?d ft0)]})
(select-rule fadd-wrap-hw-d
  {:priority 2, :requires d, :match (add.wrap ?x ?y), :type [float b64 any-width],
    :emit [(fload ft0 ?x) (fload ft1 ?y) (fadd.d ft0 ft0 ft1 0) (fstore ?d ft0)]})
(select-rule fadd-sat-hw-d
  {:priority 2, :requires d, :match (add.sat ?x ?y), :type [float b64 any-width],
    :emit [(fload ft0 ?x) (fload ft1 ?y) (fadd.d ft0 ft0 ft1 0) (fstore ?d ft0)]})
(select-rule fsub-trap-hw-d
  {:priority 2, :requires d, :match (sub.trap ?x ?y), :type [float b64 any-width],
    :emit [(fload ft0 ?x) (fload ft1 ?y) (fsub.d ft0 ft0 ft1 0) (fstore ?d ft0)]})
(select-rule fsub-wrap-hw-d
  {:priority 2, :requires d, :match (sub.wrap ?x ?y), :type [float b64 any-width],
    :emit [(fload ft0 ?x) (fload ft1 ?y) (fsub.d ft0 ft0 ft1 0) (fstore ?d ft0)]})
(select-rule fsub-sat-hw-d
  {:priority 2, :requires d, :match (sub.sat ?x ?y), :type [float b64 any-width],
    :emit [(fload ft0 ?x) (fload ft1 ?y) (fsub.d ft0 ft0 ft1 0) (fstore ?d ft0)]})
(select-rule fmul-trap-hw-d
  {:priority 2, :requires d, :match (mul.trap ?x ?y), :type [float b64 any-width],
    :emit [(fload ft0 ?x) (fload ft1 ?y) (fmul.d ft0 ft0 ft1 0) (fstore ?d ft0)]})
(select-rule fmul-wrap-hw-d
  {:priority 2, :requires d, :match (mul.wrap ?x ?y), :type [float b64 any-width],
    :emit [(fload ft0 ?x) (fload ft1 ?y) (fmul.d ft0 ft0 ft1 0) (fstore ?d ft0)]})
(select-rule fmul-sat-hw-d
  {:priority 2, :requires d, :match (mul.sat ?x ?y), :type [float b64 any-width],
    :emit [(fload ft0 ?x) (fload ft1 ?y) (fmul.d ft0 ft0 ft1 0) (fstore ?d ft0)]})
(select-rule fdiv-hw-d
  {:priority 2, :requires d, :match (div ?x ?y), :type [float b64 any-width],
    :emit [(fload ft0 ?x) (fload ft1 ?y) (fdiv.d ft0 ft0 ft1 0) (fstore ?d ft0)]})
(select-rule feq-hw-d
  {:priority 3, :requires d, :match (eq ?x ?y), :type [float b64 any-width],
    :emit [(fload ft0 ?x) (fload ft1 ?y) (feq.d ?d ft0 ft1)]})
(select-rule fne-hw-d
  {:priority 3, :requires d, :match (ne ?x ?y), :type [float b64 any-width],
    :emit [(fload ft0 ?x) (fload ft1 ?y) (feq.d ?d ft0 ft1) (xori ?d ?d 1)]})
(select-rule flt-hw-d
  {:priority 3, :requires d, :match (lt ?x ?y), :type [float b64 any-width],
    :emit [(fload ft0 ?x) (fload ft1 ?y) (flt.d ?d ft0 ft1)]})
(select-rule fle-hw-d
  {:priority 3, :requires d, :match (le ?x ?y), :type [float b64 any-width],
    :emit [(fload ft0 ?x) (fload ft1 ?y) (fle.d ?d ft0 ft1)]})
(select-rule fgt-hw-d
  {:priority 3, :requires d, :match (gt ?x ?y), :type [float b64 any-width],
    :emit [(fload ft0 ?x) (fload ft1 ?y) (flt.d ?d ft1 ft0)]})
(select-rule fge-hw-d
  {:priority 3, :requires d, :match (ge ?x ?y), :type [float b64 any-width],
    :emit [(fload ft0 ?x) (fload ft1 ?y) (fle.d ?d ft1 ft0)]})
(select-rule f2i-trap-gt-rv64-w-narrow-d
  {:priority 3, :requires (and d rv64), :match (cast.trap ?x), :type [float b64 any-width],
    :result [signed narrow gt-bound],
    :emit
    [(fload ft0 ?x) (lit ?t1 ?lo) (fload ft1 ?t1) (flt.d ?t2 ft1 ft0) (beq ?t2 zero (trap T05))
      (lit ?t3 ?hi) (fload ft1 ?t3) (flt.d ?t4 ft0 ft1) (beq ?t4 zero (trap T05))
      (fcvt.w.d ?d ft0 1) (rnormalize ?d ?d)]})
(select-rule f2i-sat-rv64-w-narrow-d
  {:priority 2, :requires (and d rv64), :match (cast ?x), :type [float b64 any-width],
    :result [signed narrow],
    :emit
    [(lit ?d 0) (fload ft0 ?x) (feq.d ?t1 ft0 ft0) (beq ?t1 zero ?l3) (lit ?d ?rmin)
      (lit ?t2 ?rmin-f) (fload ft1 ?t2) (fle.d ?t3 ft1 ft0) (beq ?t3 zero ?l3) (lit ?d ?rmax)
      (lit ?t4 ?hi) (fload ft1 ?t4) (flt.d ?t5 ft0 ft1) (beq ?t5 zero ?l3) (fcvt.w.d ?d ft0 1)
      (label ?l3) (rnormalize ?d ?d)]})
(select-rule f2i-trap-gt-rv64-w-word-d
  {:priority 3, :requires (and d rv64), :match (cast.trap ?x), :type [float b64 any-width],
    :result [signed word gt-bound],
    :emit
    [(fload ft0 ?x) (lit ?t1 ?lo) (fload ft1 ?t1) (flt.d ?t2 ft1 ft0) (beq ?t2 zero (trap T05))
      (lit ?t3 ?hi) (fload ft1 ?t3) (flt.d ?t4 ft0 ft1) (beq ?t4 zero (trap T05))
      (fcvt.w.d ?d ft0 1) (rnormalize ?d ?d)]})
(select-rule f2i-sat-rv64-w-word-d
  {:priority 2, :requires (and d rv64), :match (cast ?x), :type [float b64 any-width],
    :result [signed word],
    :emit
    [(lit ?d 0) (fload ft0 ?x) (feq.d ?t1 ft0 ft0) (beq ?t1 zero ?l3) (lit ?d ?rmin)
      (lit ?t2 ?rmin-f) (fload ft1 ?t2) (fle.d ?t3 ft1 ft0) (beq ?t3 zero ?l3) (lit ?d ?rmax)
      (lit ?t4 ?hi) (fload ft1 ?t4) (flt.d ?t5 ft0 ft1) (beq ?t5 zero ?l3) (fcvt.w.d ?d ft0 1)
      (label ?l3) (rnormalize ?d ?d)]})
(select-rule f2i-trap-rv64-l-xlen-d
  {:priority 2, :requires (and d rv64), :match (cast.trap ?x), :type [float b64 any-width],
    :result [signed xlen],
    :emit
    [(fload ft0 ?x) (lit ?t1 ?lo) (fload ft1 ?t1) (fle.d ?t2 ft1 ft0) (beq ?t2 zero (trap T05))
      (lit ?t3 ?hi) (fload ft1 ?t3) (flt.d ?t4 ft0 ft1) (beq ?t4 zero (trap T05))
      (fcvt.l.d ?d ft0 1) (rnormalize ?d ?d)]})
(select-rule f2i-sat-rv64-l-xlen-d
  {:priority 2, :requires (and d rv64), :match (cast ?x), :type [float b64 any-width],
    :result [signed xlen],
    :emit
    [(lit ?d 0) (fload ft0 ?x) (feq.d ?t1 ft0 ft0) (beq ?t1 zero ?l3) (lit ?d ?rmin)
      (lit ?t2 ?rmin-f) (fload ft1 ?t2) (fle.d ?t3 ft1 ft0) (beq ?t3 zero ?l3) (lit ?d ?rmax)
      (lit ?t4 ?hi) (fload ft1 ?t4) (flt.d ?t5 ft0 ft1) (beq ?t5 zero ?l3) (fcvt.l.d ?d ft0 1)
      (label ?l3) (rnormalize ?d ?d)]})
(select-rule f2i-trap-gt-rv64-wu-narrow-d
  {:priority 3, :requires (and d rv64), :match (cast.trap ?x), :type [float b64 any-width],
    :result [unsigned narrow gt-bound],
    :emit
    [(fload ft0 ?x) (lit ?t1 ?lo) (fload ft1 ?t1) (flt.d ?t2 ft1 ft0) (beq ?t2 zero (trap T05))
      (lit ?t3 ?hi) (fload ft1 ?t3) (flt.d ?t4 ft0 ft1) (beq ?t4 zero (trap T05))
      (fcvt.wu.d ?d ft0 1) (rnormalize ?d ?d)]})
(select-rule f2i-sat-rv64-wu-narrow-d
  {:priority 2, :requires (and d rv64), :match (cast ?x), :type [float b64 any-width],
    :result [unsigned narrow],
    :emit
    [(lit ?d 0) (fload ft0 ?x) (feq.d ?t1 ft0 ft0) (beq ?t1 zero ?l3) (lit ?d ?rmin)
      (lit ?t2 ?rmin-f) (fload ft1 ?t2) (fle.d ?t3 ft1 ft0) (beq ?t3 zero ?l3) (lit ?d ?rmax)
      (lit ?t4 ?hi) (fload ft1 ?t4) (flt.d ?t5 ft0 ft1) (beq ?t5 zero ?l3) (fcvt.wu.d ?d ft0 1)
      (label ?l3) (rnormalize ?d ?d)]})
(select-rule f2i-trap-gt-rv64-wu-word-d
  {:priority 3, :requires (and d rv64), :match (cast.trap ?x), :type [float b64 any-width],
    :result [unsigned word gt-bound],
    :emit
    [(fload ft0 ?x) (lit ?t1 ?lo) (fload ft1 ?t1) (flt.d ?t2 ft1 ft0) (beq ?t2 zero (trap T05))
      (lit ?t3 ?hi) (fload ft1 ?t3) (flt.d ?t4 ft0 ft1) (beq ?t4 zero (trap T05))
      (fcvt.wu.d ?d ft0 1) (rnormalize ?d ?d)]})
(select-rule f2i-sat-rv64-wu-word-d
  {:priority 2, :requires (and d rv64), :match (cast ?x), :type [float b64 any-width],
    :result [unsigned word],
    :emit
    [(lit ?d 0) (fload ft0 ?x) (feq.d ?t1 ft0 ft0) (beq ?t1 zero ?l3) (lit ?d ?rmin)
      (lit ?t2 ?rmin-f) (fload ft1 ?t2) (fle.d ?t3 ft1 ft0) (beq ?t3 zero ?l3) (lit ?d ?rmax)
      (lit ?t4 ?hi) (fload ft1 ?t4) (flt.d ?t5 ft0 ft1) (beq ?t5 zero ?l3) (fcvt.wu.d ?d ft0 1)
      (label ?l3) (rnormalize ?d ?d)]})
(select-rule f2i-trap-gt-rv64-lu-xlen-d
  {:priority 3, :requires (and d rv64), :match (cast.trap ?x), :type [float b64 any-width],
    :result [unsigned xlen gt-bound],
    :emit
    [(fload ft0 ?x) (lit ?t1 ?lo) (fload ft1 ?t1) (flt.d ?t2 ft1 ft0) (beq ?t2 zero (trap T05))
      (lit ?t3 ?hi) (fload ft1 ?t3) (flt.d ?t4 ft0 ft1) (beq ?t4 zero (trap T05))
      (fcvt.lu.d ?d ft0 1) (rnormalize ?d ?d)]})
(select-rule f2i-sat-rv64-lu-xlen-d
  {:priority 2, :requires (and d rv64), :match (cast ?x), :type [float b64 any-width],
    :result [unsigned xlen],
    :emit
    [(lit ?d 0) (fload ft0 ?x) (feq.d ?t1 ft0 ft0) (beq ?t1 zero ?l3) (lit ?d ?rmin)
      (lit ?t2 ?rmin-f) (fload ft1 ?t2) (fle.d ?t3 ft1 ft0) (beq ?t3 zero ?l3) (lit ?d ?rmax)
      (lit ?t4 ?hi) (fload ft1 ?t4) (flt.d ?t5 ft0 ft1) (beq ?t5 zero ?l3) (fcvt.lu.d ?d ft0 1)
      (label ?l3) (rnormalize ?d ?d)]})
(select-rule f2i-trap-gt-rv32-w-narrow-d
  {:priority 3, :requires (and d rv32), :match (cast.trap ?x), :type [float b64 any-width],
    :result [signed narrow gt-bound],
    :emit
    [(fload ft0 ?x) (lit ?t1 ?lo) (fload ft1 ?t1) (flt.d ?t2 ft1 ft0) (beq ?t2 zero (trap T05))
      (lit ?t3 ?hi) (fload ft1 ?t3) (flt.d ?t4 ft0 ft1) (beq ?t4 zero (trap T05))
      (fcvt.w.d ?d ft0 1) (rnormalize ?d ?d)]})
(select-rule f2i-sat-rv32-w-narrow-d
  {:priority 2, :requires (and d rv32), :match (cast ?x), :type [float b64 any-width],
    :result [signed narrow],
    :emit
    [(lit ?d 0) (fload ft0 ?x) (feq.d ?t1 ft0 ft0) (beq ?t1 zero ?l3) (lit ?d ?rmin)
      (lit ?t2 ?rmin-f) (fload ft1 ?t2) (fle.d ?t3 ft1 ft0) (beq ?t3 zero ?l3) (lit ?d ?rmax)
      (lit ?t4 ?hi) (fload ft1 ?t4) (flt.d ?t5 ft0 ft1) (beq ?t5 zero ?l3) (fcvt.w.d ?d ft0 1)
      (label ?l3) (rnormalize ?d ?d)]})
(select-rule f2i-trap-gt-rv32-w-xlen-d
  {:priority 3, :requires (and d rv32), :match (cast.trap ?x), :type [float b64 any-width],
    :result [signed xlen gt-bound],
    :emit
    [(fload ft0 ?x) (lit ?t1 ?lo) (fload ft1 ?t1) (flt.d ?t2 ft1 ft0) (beq ?t2 zero (trap T05))
      (lit ?t3 ?hi) (fload ft1 ?t3) (flt.d ?t4 ft0 ft1) (beq ?t4 zero (trap T05))
      (fcvt.w.d ?d ft0 1) (rnormalize ?d ?d)]})
(select-rule f2i-sat-rv32-w-xlen-d
  {:priority 2, :requires (and d rv32), :match (cast ?x), :type [float b64 any-width],
    :result [signed xlen],
    :emit
    [(lit ?d 0) (fload ft0 ?x) (feq.d ?t1 ft0 ft0) (beq ?t1 zero ?l3) (lit ?d ?rmin)
      (lit ?t2 ?rmin-f) (fload ft1 ?t2) (fle.d ?t3 ft1 ft0) (beq ?t3 zero ?l3) (lit ?d ?rmax)
      (lit ?t4 ?hi) (fload ft1 ?t4) (flt.d ?t5 ft0 ft1) (beq ?t5 zero ?l3) (fcvt.w.d ?d ft0 1)
      (label ?l3) (rnormalize ?d ?d)]})
(select-rule f2i-trap-gt-rv32-wu-narrow-d
  {:priority 3, :requires (and d rv32), :match (cast.trap ?x), :type [float b64 any-width],
    :result [unsigned narrow gt-bound],
    :emit
    [(fload ft0 ?x) (lit ?t1 ?lo) (fload ft1 ?t1) (flt.d ?t2 ft1 ft0) (beq ?t2 zero (trap T05))
      (lit ?t3 ?hi) (fload ft1 ?t3) (flt.d ?t4 ft0 ft1) (beq ?t4 zero (trap T05))
      (fcvt.wu.d ?d ft0 1) (rnormalize ?d ?d)]})
(select-rule f2i-sat-rv32-wu-narrow-d
  {:priority 2, :requires (and d rv32), :match (cast ?x), :type [float b64 any-width],
    :result [unsigned narrow],
    :emit
    [(lit ?d 0) (fload ft0 ?x) (feq.d ?t1 ft0 ft0) (beq ?t1 zero ?l3) (lit ?d ?rmin)
      (lit ?t2 ?rmin-f) (fload ft1 ?t2) (fle.d ?t3 ft1 ft0) (beq ?t3 zero ?l3) (lit ?d ?rmax)
      (lit ?t4 ?hi) (fload ft1 ?t4) (flt.d ?t5 ft0 ft1) (beq ?t5 zero ?l3) (fcvt.wu.d ?d ft0 1)
      (label ?l3) (rnormalize ?d ?d)]})
(select-rule f2i-trap-gt-rv32-wu-xlen-d
  {:priority 3, :requires (and d rv32), :match (cast.trap ?x), :type [float b64 any-width],
    :result [unsigned xlen gt-bound],
    :emit
    [(fload ft0 ?x) (lit ?t1 ?lo) (fload ft1 ?t1) (flt.d ?t2 ft1 ft0) (beq ?t2 zero (trap T05))
      (lit ?t3 ?hi) (fload ft1 ?t3) (flt.d ?t4 ft0 ft1) (beq ?t4 zero (trap T05))
      (fcvt.wu.d ?d ft0 1) (rnormalize ?d ?d)]})
(select-rule f2i-sat-rv32-wu-xlen-d
  {:priority 2, :requires (and d rv32), :match (cast ?x), :type [float b64 any-width],
    :result [unsigned xlen],
    :emit
    [(lit ?d 0) (fload ft0 ?x) (feq.d ?t1 ft0 ft0) (beq ?t1 zero ?l3) (lit ?d ?rmin)
      (lit ?t2 ?rmin-f) (fload ft1 ?t2) (fle.d ?t3 ft1 ft0) (beq ?t3 zero ?l3) (lit ?d ?rmax)
      (lit ?t4 ?hi) (fload ft1 ?t4) (flt.d ?t5 ft0 ft1) (beq ?t5 zero ?l3) (fcvt.wu.d ?d ft0 1)
      (label ?l3) (rnormalize ?d ?d)]})
(select-rule f2i-trap-wide-d
  {:priority 2, :requires d, :match (cast.trap ?x), :type [float b64 any-width], :result wide,
    :emit
    [(fload ft0 ?x) (lit ?t1 ?lo) (fload ft1 ?t1) (fle.d ?t2 ft1 ft0) (beq ?t2 zero (trap T05))
      (lit ?t3 ?hi) (fload ft1 ?t3) (flt.d ?t4 ft0 ft1) (beq ?t4 zero (trap T05))
      (call ?fix ((arg ?x)) (arg ?d)) (rnormalize ?d ?d)]})
(select-rule f2i-trap-gt-wide-d
  {:priority 3, :requires d, :match (cast.trap ?x), :type [float b64 any-width],
    :result [wide gt-bound],
    :emit
    [(fload ft0 ?x) (lit ?t1 ?lo) (fload ft1 ?t1) (flt.d ?t2 ft1 ft0) (beq ?t2 zero (trap T05))
      (lit ?t3 ?hi) (fload ft1 ?t3) (flt.d ?t4 ft0 ft1) (beq ?t4 zero (trap T05))
      (call ?fix ((arg ?x)) (arg ?d)) (rnormalize ?d ?d)]})
(select-rule f2i-sat-wide-d
  {:priority 2, :requires d, :match (cast ?x), :type [float b64 any-width], :result wide,
    :emit
    [(lit ?d 0) (fload ft0 ?x) (feq.d ?t1 ft0 ft0) (beq ?t1 zero ?l3) (lit ?d ?rmin)
      (lit ?t2 ?rmin-f) (fload ft1 ?t2) (fle.d ?t3 ft1 ft0) (beq ?t3 zero ?l3) (lit ?d ?rmax)
      (lit ?t4 ?hi) (fload ft1 ?t4) (flt.d ?t5 ft0 ft1) (beq ?t5 zero ?l3)
      (call ?fix ((arg ?x)) (arg ?d)) (label ?l3) (rnormalize ?d ?d)]})
(select-rule i2f-rv64-w-word-s
  {:priority 2, :requires (and f rv64), :match (cast ?x), :type [signed word],
    :result [float b32 any-width], :emit [(fcvt.s.w ft0 ?x 0) (fstore ?d ft0)]})
(select-rule i2f-rv64-wu-word-s
  {:priority 2, :requires (and f rv64), :match (cast ?x), :type [unsigned word],
    :result [float b32 any-width], :emit [(fcvt.s.wu ft0 ?x 0) (fstore ?d ft0)]})
(select-rule i2f-rv64-l-narrow-s
  {:priority 2, :requires (and f rv64), :match (cast ?x), :type [signed narrow],
    :result [float b32 any-width], :emit [(fcvt.s.l ft0 ?x 0) (fstore ?d ft0)]})
(select-rule i2f-rv64-l-xlen-s
  {:priority 2, :requires (and f rv64), :match (cast ?x), :type [signed xlen],
    :result [float b32 any-width], :emit [(fcvt.s.l ft0 ?x 0) (fstore ?d ft0)]})
(select-rule i2f-rv64-lu-narrow-s
  {:priority 2, :requires (and f rv64), :match (cast ?x), :type [unsigned narrow],
    :result [float b32 any-width], :emit [(fcvt.s.lu ft0 ?x 0) (fstore ?d ft0)]})
(select-rule i2f-rv64-lu-xlen-s
  {:priority 2, :requires (and f rv64), :match (cast ?x), :type [unsigned xlen],
    :result [float b32 any-width], :emit [(fcvt.s.lu ft0 ?x 0) (fstore ?d ft0)]})
(select-rule i2f-rv32-w-narrow-s
  {:priority 2, :requires (and f rv32), :match (cast ?x), :type [signed narrow],
    :result [float b32 any-width], :emit [(fcvt.s.w ft0 ?x 0) (fstore ?d ft0)]})
(select-rule i2f-rv32-w-xlen-s
  {:priority 2, :requires (and f rv32), :match (cast ?x), :type [signed xlen],
    :result [float b32 any-width], :emit [(fcvt.s.w ft0 ?x 0) (fstore ?d ft0)]})
(select-rule i2f-rv32-wu-narrow-s
  {:priority 2, :requires (and f rv32), :match (cast ?x), :type [unsigned narrow],
    :result [float b32 any-width], :emit [(fcvt.s.wu ft0 ?x 0) (fstore ?d ft0)]})
(select-rule i2f-rv32-wu-xlen-s
  {:priority 2, :requires (and f rv32), :match (cast ?x), :type [unsigned xlen],
    :result [float b32 any-width], :emit [(fcvt.s.wu ft0 ?x 0) (fstore ?d ft0)]})
(select-rule i2f-rv64-w-word-d
  {:priority 2, :requires (and d rv64), :match (cast ?x), :type [signed word],
    :result [float b64 any-width], :emit [(fcvt.d.w ft0 ?x 0) (fstore ?d ft0)]})
(select-rule i2f-rv64-wu-word-d
  {:priority 2, :requires (and d rv64), :match (cast ?x), :type [unsigned word],
    :result [float b64 any-width], :emit [(fcvt.d.wu ft0 ?x 0) (fstore ?d ft0)]})
(select-rule i2f-rv64-l-narrow-d
  {:priority 2, :requires (and d rv64), :match (cast ?x), :type [signed narrow],
    :result [float b64 any-width], :emit [(fcvt.d.l ft0 ?x 0) (fstore ?d ft0)]})
(select-rule i2f-rv64-l-xlen-d
  {:priority 2, :requires (and d rv64), :match (cast ?x), :type [signed xlen],
    :result [float b64 any-width], :emit [(fcvt.d.l ft0 ?x 0) (fstore ?d ft0)]})
(select-rule i2f-rv64-lu-narrow-d
  {:priority 2, :requires (and d rv64), :match (cast ?x), :type [unsigned narrow],
    :result [float b64 any-width], :emit [(fcvt.d.lu ft0 ?x 0) (fstore ?d ft0)]})
(select-rule i2f-rv64-lu-xlen-d
  {:priority 2, :requires (and d rv64), :match (cast ?x), :type [unsigned xlen],
    :result [float b64 any-width], :emit [(fcvt.d.lu ft0 ?x 0) (fstore ?d ft0)]})
(select-rule i2f-rv32-w-narrow-d
  {:priority 2, :requires (and d rv32), :match (cast ?x), :type [signed narrow],
    :result [float b64 any-width], :emit [(fcvt.d.w ft0 ?x 0) (fstore ?d ft0)]})
(select-rule i2f-rv32-w-xlen-d
  {:priority 2, :requires (and d rv32), :match (cast ?x), :type [signed xlen],
    :result [float b64 any-width], :emit [(fcvt.d.w ft0 ?x 0) (fstore ?d ft0)]})
(select-rule i2f-rv32-wu-narrow-d
  {:priority 2, :requires (and d rv32), :match (cast ?x), :type [unsigned narrow],
    :result [float b64 any-width], :emit [(fcvt.d.wu ft0 ?x 0) (fstore ?d ft0)]})
(select-rule i2f-rv32-wu-xlen-d
  {:priority 2, :requires (and d rv32), :match (cast ?x), :type [unsigned xlen],
    :result [float b64 any-width], :emit [(fcvt.d.wu ft0 ?x 0) (fstore ?d ft0)]})
