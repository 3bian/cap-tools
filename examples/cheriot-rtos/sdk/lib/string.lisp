;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(library string
  {:sources ["{sdk}/lib/string/strcmp.c" "{sdk}/lib/string/strlen.c"
             "{sdk}/lib/string/strnlen.c" "{sdk}/lib/string/strncpy.c"
             "{sdk}/lib/string/strstr.cc" "{sdk}/lib/string/strchr.c"
             "{sdk}/lib/string/strlcpy.c" "{sdk}/lib/string/memchr.c"
             "{sdk}/lib/string/memrchr.c" "{sdk}/lib/string/memccpy.c"]})
