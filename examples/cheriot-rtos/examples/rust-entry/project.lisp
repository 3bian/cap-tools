;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT
;; OS-012 demo 1: pure-Rust CHERIoT-RTOS compartment entry without C++ runner.

(project rust-entry
  {:include ["../../cheriot-rtos.lisp"]})

(compartment rust_entry
  {:sources ["lib.rs"]})

(firmware rust_entry
  {:libraries [freestanding debug]
    :compartments [rust_entry]
    :threads [{:name rust_entry, :compartment rust_entry, :entry run,
        :priority 1, :stack-size 1024, :trusted-stack-frames 2}]})
