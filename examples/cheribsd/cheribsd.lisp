;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(sdk cheribsd
  {:path "../../../git/cheribsd"
    :board "boards/cap_rv64y.lisp"
    :target "rv64imacy_zicsr_zifencei"
    :output :elf
    :files ["sdk/core.lisp"]
    :include ["{sdk}/sys"
      "{sdk}/sys/contrib/libfdt"
      "{sdk}/sys/contrib/ck/include"]
    :include-links {:machine "{sdk}/sys/riscv/include"}
    :generated-headers {:opt_ddb.h ""
      :opt_kstack_pages.h ""
      :opt_platform.h ""
      :opt_pmap.h ""
      :opt_sched.h ""
      :opt_watchdog.h ""
      :opt_global.h ""
      :opt_vm.h ""
      :opt_capsicum.h ""
      :opt_compat.h ""
      :opt_cheri.h ""
      :opt_ktrace.h ""
      :opt_stack.h ""
      :opt_printf.h ""
      :opt_config.h ""
      :opt_hwpmc_hooks.h ""
      :opt_inet.h ""
      :opt_inet6.h ""
      :offset.inc "struct thread_lite {\n    int td_pinned;\n};\n"}
    :kobj-interfaces ["{sdk}/sys/kern/bus_if.m"
      "{sdk}/sys/kern/device_if.m"
      "{sdk}/sys/kern/linker_if.m"
      "{sdk}/sys/dev/ofw/ofw_bus_if.m"
      "{sdk}/sys/kern/pic_if.m"
      "{sdk}/sys/libkern/iconv_converter_if.m"]
    :defines ["__FreeBSD__=15" "__unix__=1" "__unix=1" "_KERNEL" "HAVE_KERNEL_OPTION_HEADERS"]
    :flags ["--code-model" "medany" "--gcc-version" "4.2.1" "--clang-version" "18.1.8"
      "-U" "__linux__" "-U" "__linux" "-U" "__gnu_linux__" "-U" "linux"
      "-U" "__riscv_zcheripurecap" "-ffunction-sections" "-fdata-sections"]
    :ignore [:spatial :temporal]
    :link {:entry "_start"
      :gc true
      :section-start {:.text 0x80200000}
      :align {:.text 4 :.rodata 16 :.data 16 :.bss 16}
      :groups [{:out ".text" :pattern ".text.boot" :keep true}
        {:out ".text" :pattern ".text"}
        {:out ".text" :pattern ".text.*"}
        {:out ".rodata" :pattern ".rodata"}
        {:out ".rodata" :pattern ".rodata.*"}
        {:out ".data" :pattern ".data"}
        {:out ".data" :pattern ".data.*"}
        {:out ".data" :pattern ".sdata"}
        {:out ".data" :pattern ".sdata.*"}
        {:out ".bss" :pattern ".bss"}
        {:out ".bss" :pattern ".bss.*"}
        {:out ".bss" :pattern ".sbss"}
        {:out ".bss" :pattern ".sbss.*"}
        {:out ".bss" :pattern "COMMON"}]
      :defines {:__bss_start "__start_.bss"
        :__bss_end "__stop_.bss"}
      :order [".text" ".rodata" ".data" ".got" "__cap_relocs" ".bss"]}})
