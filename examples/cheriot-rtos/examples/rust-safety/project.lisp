;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT
;; OS-012 demo 3: Rust spatial bounds & temporal safety checks on CHERIoT.

(project rust-safety
  {:include ["../../cheriot-rtos.lisp"]})

(compartment rust_safety
  {:sources ["lib.rs"]})

(firmware rust_safety
  {:libraries [freestanding debug]
    :compartments [rust_safety]
    :threads [{:name rust_safety, :compartment rust_safety, :entry run,
        :priority 1, :stack-size 1024, :trusted-stack-frames 2}]})
