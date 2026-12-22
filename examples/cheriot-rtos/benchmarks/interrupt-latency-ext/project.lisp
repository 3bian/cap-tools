;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(project interrupt-latency-external-benchmark
  {:include ["../../cheriot-rtos.lisp"]})

(compartment interrupt_bench
  {:needs [crt freestanding stdio debug]
   :defines ["BOARD=sail" "METRIC=rdcycle" "IRQ_SOURCE_ibex_revoker"
             "DEBUG_INTERRUPT_BENCH=false"]
   :revocable-memory true
   :sources ["{sdk}/../benchmarks/interrupt-latency-ext/interrupt_bench.cc"]})

(firmware interrupt-benchmark
  {:compartments [interrupt_bench]
   :threads [{:name high, :compartment interrupt_bench, :entry entry_high_priority, :priority 2,
              :stack-size 1024, :trusted-stack-frames 4}
             {:name low, :compartment interrupt_bench, :entry entry_low_priority, :priority 1,
              :stack-size 1024, :trusted-stack-frames 4}]})
