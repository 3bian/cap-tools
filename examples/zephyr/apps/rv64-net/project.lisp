;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(project zephyr-rv64-net
  {:include ["../../zephyr-rv64.lisp"]
    :kconfig {:CONFIG_HEAP_MEM_POOL_SIZE 8192
      :CONFIG_MAIN_STACK_SIZE 4096
      :CONFIG_ISR_STACK_SIZE 4096
      :CONFIG_THREAD_MONITOR true
      :CONFIG_SYS_CLOCK_TICKS_PER_SEC 1000}})

(compartment app
  {:sources ["main.c"]})

(firmware zephyr_rv64_net
  {:compartments [app]
    :libraries [zephyr_core zephyr_thread_monitor]})
