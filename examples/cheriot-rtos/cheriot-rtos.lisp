;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(sdk cheriot-rtos
  {:path "../../../git/cheriot-rtos/sdk"
   :board "sdk/boards/sail.lisp"
   :files ["sdk/core.lisp"
           "sdk/lib/atomic.lisp"
           "sdk/lib/clock.lisp"
           "sdk/lib/cxxrt.lisp"
           "sdk/lib/event_group.lisp"
           "sdk/lib/microvium.lisp"
           "sdk/lib/queue.lisp"
           "sdk/lib/randombytes.lisp"
           "sdk/lib/stdio.lisp"
           "sdk/lib/string.lisp"
           "sdk/lib/strtol.lisp"
           "sdk/lib/thread_pool.lisp"
           "sdk/lib/time.lisp"
           "sdk/lib/softfloat.lisp"
           "sdk/lib/math.lisp"]
   :include ["{sdk}/include/c++-config" "{sdk}/include/libc++" "{sdk}/include"]
   :flags ["-nostdinc" "-g" "-fshort-wchar" "-ffunction-sections" "-fdata-sections"
           "-fomit-frame-pointer" "-fno-builtin-setjmp" "-fno-builtin-longjmp"
           "-fno-builtin-printf" "-fno-exceptions" "-fno-asynchronous-unwind-tables"
           "-fno-c++-static-destructors" "-fno-rtti"]})
