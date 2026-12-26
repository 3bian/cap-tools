;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(board cap_rv64
  {:cpu "rv64"
    :memory {:ram {:origin 0x80000000, :size 0x10000000}}
    :devices {:sifive_test {:address 0x00100000, :size 0x1000}
      :clint       {:address 0x02000000, :size 0x10000}
      :plic        {:address 0x0c000000, :size 0x4000000}
      :uart0       {:address 0x10000000, :size 0x100}
      :virtio_net  {:address 0x10001000, :size 0x1000}}
    :run {:target "rv64imac_zicsr_zifencei"
      :options ["--privileges" "m" "--steps" "20000000"]}
    :kconfig {:CONFIG_BOARD "cap_rv64"
      :CONFIG_BOARD_REVISION ""
      :CONFIG_BOARD_TARGET "cap_rv64/qemu_virt_riscv64"
      :CONFIG_BOARD_CAP_RV64 true
      :CONFIG_BOARD_CAP_RV64_QEMU_VIRT_RISCV64 true
      :CONFIG_BOARD_QUALIFIERS "qemu_virt_riscv64"
      :CONFIG_SOC "qemu_virt_riscv64"
      :CONFIG_SOC_FAMILY "qemu_virt_riscv"
      :CONFIG_SOC_FAMILY_QEMU_VIRT_RISCV true
      :CONFIG_SOC_QEMU_VIRT_RISCV64 true
      :CONFIG_SRAM_SIZE 262144
      :CONFIG_SRAM_BASE_ADDRESS 0x80000000
      :CONFIG_SRAM_OFFSET 0
      :CONFIG_FLASH_SIZE 0
      :CONFIG_FLASH_BASE_ADDRESS 0
      :CONFIG_SYS_CLOCK_HW_CYCLES_PER_SEC 10000000
      :CONFIG_SYS_CLOCK_TICKS_PER_SEC 10000
      :CONFIG_DT_HAS_NS16550_ENABLED true
      :CONFIG_DT_HAS_QEMU_RISCV_VIRT_ENABLED true
      :CONFIG_DT_HAS_RISCV_CPU_INTC_ENABLED true
      :CONFIG_DT_HAS_RISCV_MACHINE_TIMER_ENABLED true
      :CONFIG_DT_HAS_SIFIVE_CLINT0_ENABLED true
      :CONFIG_DT_HAS_SIFIVE_PLIC_1_0_0_ENABLED true}
    :dts {:chosen {:zephyr_console "uart0"
        :zephyr_shell_uart "uart0"
        :zephyr_sram "ram0"}
      :nodes [{:path "/"
          :compatible ["riscv-virtio"]
          :props {:address_cells 2
            :size_cells 2}}
        {:path "/chosen"}
        {:path "/flash@20000000"
          :label "flash0"
          :compatible ["cfi-flash"]
          :reg [0x20000000 0x2000000]}
        {:path "/memory@80000000"
          :label "ram0"
          :compatible ["mmio-sram"]
          :reg [0x80000000 0x10000000]}
        {:path "/soc"
          :compatible ["simple-bus"]
          :props {:address_cells 2
            :size_cells 2}}
        {:path "/cpus"
          :props {:address_cells 1
            :size_cells 0
            :timebase_frequency 10000000}}
        {:path "/cpus/cpu@0"
          :label "cpu0"
          :compatible ["qemu,riscv-virt" "riscv"]
          :reg [0 0]
          :props {:device_type "cpu"
            :riscv_isa "rv64imac"
            :clock_frequency 10000000}}
        {:path "/cpus/cpu@0/interrupt-controller"
          :label "hlic0"
          :compatible ["riscv,cpu-intc"]
          :props {:interrupt_controller true
            :interrupt_cells 1}}
        {:path "/soc/interrupt-controller@c000000"
          :label "plic"
          :compatible ["sifive,plic-1.0.0"]
          :reg [0x0c000000 0x04000000]
          :interrupts [{:irq 11 :controller "hlic0"}
            {:irq 9  :controller "hlic0"}]
          :irq-level 1
          :requires ["hlic0"]
          :props {:riscv_ndev 1024
            :riscv_max_priority 7
            :interrupt_controller true
            :interrupt_cells 2}}
        {:path "/uart@10000000"
          :label "uart0"
          :compatible ["ns16550"]
          :reg [0x10000000 0x100]
          :interrupts [{:irq 10 :priority 1 :controller "plic"}]
          :irq-level 2
          :interrupt-parent "plic"
          :requires ["plic"]
          :props {:reg_shift 0
            :io_mapped 0
            :clock_frequency 3686400
            :hw_flow_control 0
            :parity "none"}}
        {:path "/soc/clint@2000000"
          :label "clint"
          :compatible ["sifive,clint0"]
          :reg [0x02000000 0x10000]
          :interrupts [{:irq 3 :controller "hlic0"}
            {:irq 7 :controller "hlic0"}]
          :irq-level 1
          :requires ["hlic0"]}
        {:path "/soc/timer@200bff8"
          :label "mtimer"
          :compatible ["riscv,machine-timer"]
          :reg [0x0200bff8 8 0x02004000 8]
          :reg-names ["mtime" "mtimecmp"]
          :interrupts [{:irq 7 :controller "hlic0"}]
          :irq-level 1
          :requires ["hlic0"]}]}})
