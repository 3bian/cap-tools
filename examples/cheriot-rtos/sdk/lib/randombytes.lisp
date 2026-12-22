;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(compartment randombytes {:needs [cxxrt], :sources ["{sdk}/lib/randombytes/randombytes.cc"]})
