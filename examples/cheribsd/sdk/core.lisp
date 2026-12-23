;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(library cheribsd_core
  {:sources ["{sdk}/sys/riscv/riscv/sbi.c"
      "{sdk}/sys/riscv/riscv/cache.c"
      "{sdk}/sys/riscv/riscv/clock.c"
      "{sdk}/sys/contrib/libfdt/fdt.c"
      "{sdk}/sys/contrib/libfdt/fdt_strerror.c"
      "{sdk}/sys/libkern/strcmp.c"
      "{sdk}/sys/libkern/strncmp.c"
      "{sdk}/sys/libkern/strlcpy.c"
      "{sdk}/sys/libkern/memset.c"
      "{sdk}/sys/libkern/memcmp.c"
      "{sdk}/sys/libkern/memchr.c"
      "{sdk}/sys/libkern/strchr.c"
      "{sdk}/sys/libkern/strnlen.c"
      "{sdk}/sys/libkern/bcopy.c"
      "{sdk}/sys/libkern/crc16.c"]})
