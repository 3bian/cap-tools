;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(library cxxrt
  {:needs [locks], :defines ["DEBUG_CXXRT=false"], :sources ["{sdk}/lib/cxxrt/guard.cc"]})
