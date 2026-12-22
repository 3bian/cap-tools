;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(project compartment-call-benchmark
  {:include ["../../cheriot-rtos.lisp"]})

(compartment callee
  {:defines ["METRIC=rdcycle"], :sources ["{sdk}/../benchmarks/compartment-call/callee.cc"]})

(compartment callee_seh
  {:sources ["{sdk}/../benchmarks/compartment-call/callee_seh.cc"
             "{sdk}/lib/unwind_error_handler/unwind.S"]})

(compartment callee_ueh {:sources ["{sdk}/../benchmarks/compartment-call/callee_ueh.cc"]})

(compartment caller
  {:defines ["BOARD=sail" "METRIC=rdcycle" "DEBUG_CALLER=false"]
   :sources ["{sdk}/../benchmarks/compartment-call/caller.cc"]})

(library libcallee
  {:defines ["METRIC=rdcycle"], :sources ["{sdk}/../benchmarks/compartment-call/libcallee.cc"]})

(firmware compartment-call-benchmark
  {:libraries [crt freestanding atomic stdio string debug libcallee]
   :compartments [caller callee callee_seh callee_ueh]
   :threads [{:name caller-256, :compartment caller, :entry run, :priority 1, :stack-size 256,
              :trusted-stack-frames 3}
             {:name caller-512, :compartment caller, :entry run, :priority 1, :stack-size 512,
              :trusted-stack-frames 3}
             {:name caller-1024, :compartment caller, :entry run, :priority 1, :stack-size 1024,
              :trusted-stack-frames 3}
             {:name caller-2048, :compartment caller, :entry run, :priority 1, :stack-size 2048,
              :trusted-stack-frames 3}
             {:name caller-4096, :compartment caller, :entry run, :priority 1, :stack-size 4096,
              :trusted-stack-frames 3}]})
