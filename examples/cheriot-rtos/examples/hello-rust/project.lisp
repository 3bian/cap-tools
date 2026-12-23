;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(project hello-rust
  {:include ["../../cheriot-rtos.lisp"]})

(compartment hello_rust
  {:sources ["runner.cc" "lib.rs"]})

(firmware hello_rust
  {:libraries [freestanding debug]
    :compartments [hello_rust]
    :threads [{:name hello_rust, :compartment hello_rust, :entry run,
        :priority 1, :stack-size 1024, :trusted-stack-frames 2}]})
