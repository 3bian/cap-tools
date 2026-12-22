;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(project allocation-benchmark
  {:include ["../../cheriot-rtos.lisp"]})

(compartment allocbench
  {:needs [crt freestanding atomic stdio debug]
   :defines ["MALLOC_QUOTA=1000000" "BOARD=sail" "DEBUG_ALLOCBENCH=false"]
   :sources ["{sdk}/../benchmarks/allocation/alloc.cc"]})

(firmware allocator-benchmark
  {:compartments [allocbench]
   :threads [{:name main, :compartment allocbench, :entry run, :priority 1, :stack-size 1024,
              :trusted-stack-frames 4}]})
