;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT
;; OS-012 demo 2: cross-compartment Rust-to-Rust calls and sealed token handling.

(project rust-compartments
  {:include ["../../cheriot-rtos.lisp"]})

(compartment rust_vault
  {:sources ["vault.rs"]})

(compartment rust_client
  {:sources ["client.rs"]})

(firmware rust_compartments
  {:libraries [freestanding debug]
    :compartments [rust_vault rust_client]
    :threads [{:name rust_client, :compartment rust_client, :entry run,
        :priority 1, :stack-size 1024, :trusted-stack-frames 4}]})
