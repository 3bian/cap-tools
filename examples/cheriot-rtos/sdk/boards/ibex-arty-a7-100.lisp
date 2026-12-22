;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(board ibex-arty-a7-100
  {:inherit ibex-safe-simulator
   :remove [:run]
   :driver-include ["{sdk}/include/platform/arty-a7" "{sdk}/include/platform/synopsis"
                    "{sdk}/include/platform/ibex"
                    "{sdk}/include/platform/microsoft_cheriot_safe"
                    "{sdk}/include/platform/generic-riscv"]
   :clock 33000000
   :tick-rate 100
   :simulation false
   :interrupts [{:name RevokerInterrupt, :number 1, :priority 2, :edge-triggered true}
                {:name UARTInterrupt, :number 2, :priority 3, :edge-triggered true}
                {:name EthernetTransmitInterrupt, :number 3, :priority 3}
                {:name EthernetReceiveInterrupt, :number 4, :priority 3}]
   :devices {:gpio_led0 {:address #x8f00f000, :size #x800}
             :kunyan_ethernet {:address #x14004000, :size #x4000}}})
