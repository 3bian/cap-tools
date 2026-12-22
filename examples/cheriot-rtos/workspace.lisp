;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(workspace cheriot-rtos
  {:projects ["examples/hello-world/project.lisp"
              "examples/hello-compartment/project.lisp"
              "examples/hello-safe-compartment/project.lisp"
              "examples/temporal-safety/project.lisp"
              "examples/sealing/project.lisp"
              "examples/producer-consumer/project.lisp"
              "examples/error-handling/project.lisp"
              "examples/memory-safety/project.lisp"
              "examples/javascript/project.lisp"
              "examples/audit/project.lisp"
              "benchmarks/allocation/project.lisp"
              "benchmarks/compartment-call/project.lisp"
              "benchmarks/interrupt-latency/project.lisp"
              "benchmarks/interrupt-latency-ext/project.lisp"
              "benchmarks/stack-usage/project.lisp"
              "exercises/compartmentalisation/project.lisp"
              "tests/project.lisp"
              "tests/extra/hardware-revoker-irqs/project.lisp"
              "tests/extra/keep-ticking/project.lisp"
              "tests/extra/regress-double-ref-shared/project.lisp"
              "tests/extra/regress-thread-exit-irq/project.lisp"]})
