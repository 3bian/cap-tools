;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(library stdio
  {:needs [string], :defines ["CHERIOT_NO_DOUBLE_PRINTING"],
    :sources ["{sdk}/lib/stdio/printf.cc"]})
