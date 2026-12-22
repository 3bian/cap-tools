;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(project stack-usage-benchmark
  {:include ["../../cheriot-rtos.lisp"]})

(compartment callee {:sources ["{sdk}/../benchmarks/stack-usage/callee.cc"]})

(compartment caller
  {:defines ["BOARD=sail"], :sources ["{sdk}/../benchmarks/stack-usage/caller.cc"]})

(firmware stack-usage-benchmark
  {:libraries [crt freestanding atomic stdio debug]
   :compartments [caller callee]
   :threads [{:name caller, :compartment caller, :entry run, :priority 1, :stack-size 4096,
              :trusted-stack-frames 3}]})
