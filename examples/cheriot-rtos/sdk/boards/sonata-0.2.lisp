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
    :revocable-start 0x100000
    :interrupts [{:name UartRxWatermark, :number 2, :priority 3, :edge-triggered true}
      {:name EthernetInterrupt, :number 47, :priority 3}]
    :devices {:shadow {:address 0x30000000, :size 0x4000}
      :gpio {:address 0x80000000, :size 0x20}
      :clint {:address 0x80040000, :size 0x10000}
      :uart {:address 0x80100000, :size 0x34}
      :i2c0 {:address 0x80200000, :size 0x80}
      :i2c1 {:address 0x80201000, :size 0x80}
      :spi0 {:address 0x80300000, :size 0x1000}
      :spi1 {:address 0x80301000, :size 0x1000}
      :spi2 {:address 0x80302000, :size 0x1000}
      :rgbled {:address 0x80009000, :size 0x20}
      :plic {:address 0x88000000, :size 0x400000}}
    :memory {:ram {:origin 0x101000, :size 0x3f000}}})
