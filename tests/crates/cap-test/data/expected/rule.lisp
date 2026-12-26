;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(case rule "and-not-zbb" fires zbb)
(case rule "and-not-zbb" fallback zbb)
(case rule "and-base" fires)
(case rule "shift-add-zba" fires zba)
(case rule "shift-add-zba" fallback zba)
(case rule "shift-add-zba" equal)
(case rule "add-i32-v" fires v)
(case rule "add-i32-v" fallback v)
(case rule "add-i32-v" vlen 128)
(case rule "add-i32-v" vlen 256)
