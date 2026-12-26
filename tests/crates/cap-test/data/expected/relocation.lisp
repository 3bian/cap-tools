;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(case relocation "BRANCH" in-range)
(case relocation "BRANCH" out-of-range)
(case relocation "RELATIVE" written)
(case relocation "RELAX" accepted)
