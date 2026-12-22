;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(library zephyr_arch_riscv
  {:sources [{:path "{sdk}/soc/common/riscv-privileged/vector.S" :flags ["-D_ASMLANGUAGE"]}
             {:path "{sdk}/arch/riscv/core/reset.S" :flags ["-D_ASMLANGUAGE"]}
             {:path "{sdk}/arch/riscv/core/isr.S" :flags ["-D_ASMLANGUAGE"]}
             {:path "{sdk}/arch/riscv/core/switch.S" :flags ["-D_ASMLANGUAGE"]}
             {:path "{sdk}/soc/common/riscv-privileged/soc_irq.S" :flags ["-D_ASMLANGUAGE"]}
             "{sdk}/arch/riscv/core/cheri/cheri_funcs.c"
             "{sdk}/arch/riscv/core/cpu_idle.c"
             "{sdk}/arch/riscv/core/fatal.c"
             "{sdk}/arch/riscv/core/irq_manage.c"
             "{sdk}/arch/riscv/core/prep_c.c"
             "{sdk}/arch/riscv/core/reboot.c"
             "{sdk}/arch/riscv/core/thread.c"
             "{sdk}/arch/common/multilevel_irq.c"
             "{sdk}/arch/common/sw_isr_common.c"
             "{sdk}/soc/common/riscv-privileged/soc_common_irq.c"
             "{sdk}/soc/qemu/virt_riscv/common/soc.c"]})

(library zephyr_drivers
  {:sources ["{sdk}/drivers/console/uart_console.c"
             "{sdk}/drivers/interrupt_controller/intc_plic.c"
             "{sdk}/drivers/serial/uart_ns16550.c"
             "{sdk}/drivers/timer/riscv_machine_timer.c"
             "{sdk}/drivers/timer/sys_clock_init.c"]})

(library zephyr_kernel
  {:sources ["{sdk}/kernel/banner.c"
             "{sdk}/kernel/busy_wait.c"
             "{sdk}/kernel/condvar.c"
             "{sdk}/kernel/device.c"
             "{sdk}/kernel/dynamic_disabled.c"
             "{sdk}/kernel/errno.c"
             "{sdk}/kernel/fatal.c"
             "{sdk}/kernel/float.c"
             "{sdk}/kernel/idle.c"
             "{sdk}/kernel/init.c"
             "{sdk}/kernel/kheap.c"
             "{sdk}/kernel/mailbox.c"
             "{sdk}/kernel/main_weak.c"
             "{sdk}/kernel/mem_slab.c"
             "{sdk}/kernel/mempool.c"
             "{sdk}/kernel/msg_q.c"
             "{sdk}/kernel/mutex.c"
             "{sdk}/kernel/pipe.c"
             "{sdk}/kernel/queue.c"
             "{sdk}/kernel/sched.c"
             "{sdk}/kernel/sem.c"
             "{sdk}/kernel/stack.c"
             "{sdk}/kernel/system_work_q.c"
             "{sdk}/kernel/thread.c"
             "{sdk}/kernel/timeout.c"
             "{sdk}/kernel/timer.c"
             "{sdk}/kernel/timeslicing.c"
             "{sdk}/kernel/version.c"
             "{sdk}/kernel/work.c"]})

(library zephyr_os_lib
  {:sources ["{sdk}/lib/heap/heap.c"
             "{sdk}/lib/os/assert.c"
             "{sdk}/lib/os/cbprintf.c"
             "{sdk}/lib/os/cbprintf_complete.c"
             "{sdk}/lib/os/cbprintf_packaged.c"
             "{sdk}/lib/os/printk.c"
             "{sdk}/lib/os/sem.c"
             "{sdk}/lib/os/thread_entry.c"
             "{sdk}/lib/utils/bitarray.c"
             "{sdk}/lib/utils/dec.c"
             "{sdk}/lib/utils/hex.c"
             "{sdk}/lib/utils/last_section_id.c"
             "{sdk}/lib/utils/rb.c"
             "{sdk}/lib/utils/ring_buffer.c"
             "{sdk}/lib/utils/timeutil.c"
             "{sdk}/subsys/tracing/tracing_none.c"]})

(library zephyr_libc_minimal
  {:sources ["{sdk}/lib/libc/common/source/stdlib/abort.c"
             "{sdk}/lib/libc/common/source/stdlib/malloc.c"
             "{sdk}/lib/libc/common/source/string/strnlen.c"
             "{sdk}/lib/libc/common/source/time/asctime.c"
             "{sdk}/lib/libc/common/source/time/ctime.c"
             "{sdk}/lib/libc/common/source/time/gmtime_r.c"
             "{sdk}/lib/libc/common/source/time/localtime_r_utc.c"
             "{sdk}/lib/libc/minimal/source/math/sqrt.c"
             "{sdk}/lib/libc/minimal/source/math/sqrtf.c"
             "{sdk}/lib/libc/minimal/source/stdlib/atoi.c"
             "{sdk}/lib/libc/minimal/source/stdlib/bsearch.c"
             "{sdk}/lib/libc/minimal/source/stdlib/exit.c"
             "{sdk}/lib/libc/minimal/source/stdlib/qsort.c"
             "{sdk}/lib/libc/minimal/source/stdlib/strtol.c"
             "{sdk}/lib/libc/minimal/source/stdlib/strtoll.c"
             "{sdk}/lib/libc/minimal/source/stdlib/strtoul.c"
             "{sdk}/lib/libc/minimal/source/stdlib/strtoull.c"
             "{sdk}/lib/libc/minimal/source/stdout/fprintf.c"
             "{sdk}/lib/libc/minimal/source/stdout/sprintf.c"
             "{sdk}/lib/libc/minimal/source/stdout/stdout_console.c"
             "{sdk}/lib/libc/minimal/source/string/strerror.c"
             "{sdk}/lib/libc/minimal/source/string/string.c"
             "{sdk}/lib/libc/minimal/source/string/strncasecmp.c"
             "{sdk}/lib/libc/minimal/source/string/strspn.c"
             "{sdk}/lib/libc/minimal/source/string/strstr.c"
             "{sdk}/lib/libc/minimal/source/time/gmtime.c"]})

(library zephyr_thread_monitor
  {:sources ["{sdk}/kernel/thread_monitor.c"]})

(library zephyr_core
  {:needs [zephyr_arch_riscv zephyr_drivers zephyr_kernel zephyr_os_lib zephyr_libc_minimal]
   :sources []})
