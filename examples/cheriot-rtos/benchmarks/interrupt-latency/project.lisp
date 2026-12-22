;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(project interrupt-latency-benchmark
  {:include ["../../cheriot-rtos.lisp"]})

(compartment interrupt_bench
  {:needs [crt freestanding stdio debug]
   :defines ["BOARD=sail" "DEBUG_INTERRUPT_BENCH=false"]
   :sources ["{sdk}/../benchmarks/interrupt-latency/interrupt_bench.cc"]})

(firmware interrupt-benchmark
  {:compartments [interrupt_bench]
   :threads [{:name high-4096, :compartment interrupt_bench, :entry entry_high_priority,
              :priority 2, :stack-size 4096, :trusted-stack-frames 4}
             {:name high-2048, :compartment interrupt_bench, :entry entry_high_priority,
              :priority 2, :stack-size 2048, :trusted-stack-frames 4}
             {:name high-1024, :compartment interrupt_bench, :entry entry_high_priority,
              :priority 2, :stack-size 1024, :trusted-stack-frames 4}
             {:name high-512, :compartment interrupt_bench, :entry entry_high_priority,
              :priority 2, :stack-size 512, :trusted-stack-frames 4}
             {:name low-512, :compartment interrupt_bench, :entry entry_low_priority,
              :priority 1, :stack-size 512, :trusted-stack-frames 4}]})
