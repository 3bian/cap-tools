;; Uses every kind once, on the sample files beside it.
(coverage sample
  (grammar tiny "tiny.ebnf" start (separator " ") (sample letter "a") (sample number "7")
    (reject "tiny:item/3" none))
  (opcodes "operands.lisp" "table.lisp")
  (rules "rules.lisp" (vlen 128 256))
  (relocations "relocations.lisp")
  (flags "flags.lisp")
  (codes "codes.lisp" Q)
  (list form "forms.lisp" form)
  (list operation (items load store) (cross plain cheri))
  (covers code "Q001" "main.rs" hand_cover))
