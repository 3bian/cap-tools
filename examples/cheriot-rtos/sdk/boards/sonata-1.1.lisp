;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(board sonata-1.1
  {:cpu "cheriot-ibex"
    :defines ["IBEX" "SONATA=10100" "SUNBURST" "ipconfigDRIVER_INCLUDED_RX_IP_CHECKSUM=1"
      "ipconfigDRIVER_INCLUDED_TX_IP_CHECKSUM=1" "STDERR_TO_STDOUT=1"]
    :driver-include ["{sdk}/include/platform/sunburst" "{sdk}/include/platform/ibex"
      "{sdk}/include/platform/generic-riscv"]
    :revoker :hardware
    :clock 40000000
    :tick-rate 100
    :simulation false
    :revocable-start 0x100000
    :interrupts [{:name RevokerInterrupt, :number 1, :priority 2, :edge-triggered true}
      {:name EthernetInterrupt, :number 2, :priority 3}
      {:name UsbDevInterrupt, :number 3, :priority 3}
      {:name Uart0Interrupt, :number 8, :priority 3}
      {:name Uart1Interrupt, :number 9, :priority 3}
      {:name Uart2Interrupt, :number 10, :priority 3}
      {:name I2c0Interrupt, :number 16, :priority 3}
      {:name I2c1Interrupt, :number 17, :priority 3}
      {:name SpiLcdInterrupt, :number 24, :priority 3}
      {:name SpiEthmacInterrupt, :number 25, :priority 3}
      {:name Spi0Interrupt, :number 26, :priority 3}
      {:name Spi1Interrupt, :number 27, :priority 3}
      {:name Spi2Interrupt, :number 28, :priority 3}]
    :devices {:shadow {:address 0x30000000, :size 0x800}
      :gpio_board {:address 0x80000000, :size 0x1c}
      :gpio_rpi {:address 0x80000040, :size 0x1c}
      :gpio_arduino {:address 0x80000080, :size 0x1c}
      :gpio_pmod0 {:address 0x800000c0, :size 0x1c}
      :gpio_pmod1 {:address 0x80000100, :size 0x1c}
      :gpio_pmodc {:address 0x80000140, :size 0x1c}
      :pwm {:address 0x80001000, :size 0x30}
      :pwm_lcd {:address 0x80001030, :size 0x8}
      :pinmux_pins_sinks {:address 0x80005000, :size 0x55}
      :pinmux_block_sinks {:address 0x80005800, :size 0x46}
      :rgbled {:address 0x80009000, :size 0x20}
      :revoker {:address 0x8000a000, :size 0x1000}
      :adc {:address 0x8000b000, :size 0x1000}
      :clint {:address 0x80040000, :size 0x10000}
      :uart {:address 0x80100000, :size 0x34}
      :uart1 {:address 0x80101000, :size 0x34}
      :uart2 {:address 0x80102000, :size 0x34}
      :i2c0 {:address 0x80200000, :size 0x80}
      :i2c1 {:address 0x80201000, :size 0x80}
      :spi_lcd {:address 0x80300000, :size 0x1000}
      :spi_ethmac {:address 0x80301000, :size 0x1000}
      :spi0 {:address 0x80302000, :size 0x1000}
      :spi1 {:address 0x80303000, :size 0x1000}
      :spi2 {:address 0x80304000, :size 0x1000}
      :usbdev {:address 0x80400000, :size 0x1000}
      :plic {:address 0x88000000, :size 0x400000}}
    :memory
    {:code {:origin 0x40000000, :size 0x100000}, :data {:origin 0x101000, :size 0x1f000}}})
