;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT
;; OS-012 demo 4: Rust compartment exercising CHERIoT-RTOS VirtIO-net networking.

(project rust-net
  {:board "sail-rust-net.lisp"
    :include ["../../cheriot-rtos.lisp"
      "../../../cheriot-network-stack/network-stack.lisp"]})

(compartment rust_net
  {:sources ["lib.rs" "runner.cc"]})

(firmware rust_net
  {:libraries [freestanding debug]
    :compartments [rust_net]
    :threads [{:name rust_net, :compartment rust_net, :entry run,
        :priority 1, :stack-size 2048, :trusted-stack-frames 4}]})
