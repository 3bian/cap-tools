;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(library microvium
  {:needs [freestanding string]
    :include ["{sdk}/include/microvium" "{sdk}/lib/microvium"]
    :flags ["-Wno-constant-logical-operand"]
    :sources ["{sdk}/third_party/microvium/dist-c/microvium.c"]})
