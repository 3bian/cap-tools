;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(board sonata-0.2
  {:cpu "cheriot-ibex"
   :defines ["IBEX" "SONATA=200" "SUNBURST" "DEFAULT_UART_BAUD_RATE=115200"
             "ipconfigDRIVER_INCLUDED_RX_IP_CHECKSUM=1"
             "ipconfigDRIVER_INCLUDED_TX_IP_CHECKSUM=1" "CHERIOT_NO_SAIL_83"]
   :driver-include ["{sdk}/include/platform/sunburst/v0.2" "{sdk}/include/platform/sunburst"
                    "{sdk}/include/platform/generic-riscv"]
   :revoker :software
   :clock 30000000
   :tick-rate 100
   :simulation false
   :revocable-start #x100000
   :interrupts [{:name UartRxWatermark, :number 2, :priority 3, :edge-triggered true}
                {:name EthernetInterrupt, :number 47, :priority 3}]
   :devices {:shadow {:address #x30000000, :size #x4000}
             :gpio {:address #x80000000, :size #x20}
             :clint {:address #x80040000, :size #x10000}
             :uart {:address #x80100000, :size #x34}
             :i2c0 {:address #x80200000, :size #x80}
             :i2c1 {:address #x80201000, :size #x80}
             :spi0 {:address #x80300000, :size #x1000}
             :spi1 {:address #x80301000, :size #x1000}
             :spi2 {:address #x80302000, :size #x1000}
             :rgbled {:address #x80009000, :size #x20}
             :plic {:address #x88000000, :size #x400000}}
   :memory {:ram {:origin #x101000, :size #x3f000}}})
