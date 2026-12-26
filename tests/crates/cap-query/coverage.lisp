;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(coverage cap-query
  (grammar query "crates/cap-query/src/grammar.ebnf" statement (separator " ")
    (sample relation "node") (sample column "atom") (sample name "v")
    (sample integer "1") (sample value "1")
    (sample pattern "'(a)") (sample datum "'(x)")
    (accept "query:option/4" "(select [atom] {:from node, :order-by atom})")
    (accept "query:order/1" "(select [atom] {:from node, :order-by atom})")
    (accept "query:order/2" "(select [atom] {:from node, :order-by [atom :asc]})")
    (accept "query:order/2.1" "(select [atom] {:from node, :order-by [atom :asc]})")
    (accept "query:order/2.2" "(select [atom] {:from node, :order-by [atom :desc]})")
    (accept "query:view/1.1" "(view v [atom] (select [atom] {:from node}))")
    (accept "query:cond/4" "(select [atom] {:from node, :where (match form '(a))})"))
  (codes "tables/codes.lisp" Q)
  (covers code "Q001" "select.rs" grammar_rejects)
  (covers code "Q002" "select.rs" grammar_rejects)
  (covers code "Q003" "edits.rs" derived_relations_are_read_only)
  (covers code "Q004" "edits.rs" an_edit_that_breaks_the_file_is_refused)
  (flags "tests/crates/cap-query/flags.lisp"))
