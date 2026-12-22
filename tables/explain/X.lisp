;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(explain X001
  "Converted C or C++ definitely uses memory after its lifetime ended. This always fails the build.")
(explain X002
  "Converted C or C++ definitely accesses memory outside its bounds. This always fails the build.")
(explain X003
  "The converter could not prove the lifetimes of some pointers. This fails the build unless `--ignore-temporal` is given, which keeps the region as `(unsafe {:ignore :temporal, ...} ...)`.")
(explain X004
  "The converter could not establish bounds for some accesses. This fails the build unless `--ignore-spatial` is given, which keeps the region as `(unsafe {:ignore :spatial, ...} ...)`.")
(explain X005
  "The source uses a construct the converter does not cover. The message names the construct.")
(explain X006
  "The C, C++ or Rust source does not follow its language's grammar.")
(explain X007
  "The C preprocessor failed: a missing include, a bad directive or `#error`.")
