;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(sdk zephyr
  {:path "../../../git/cheri-zephyr"
   :board "boards/cap_rv64y.lisp"
   :target "rv64imacy_zicsr_zifencei"
   :output :elf
   :files ["sdk/core.lisp"]
   :include ["{sdk}/kernel/include"
             "{sdk}/arch/riscv/include"
             "{sdk}/arch/common/include"
             "{sdk}/include/zephyr/arch/riscv/common"
             "{sdk}/include"
             "{sdk}/soc/qemu/virt_riscv"
             "{sdk}/soc/common/riscv-privileged"
             "{sdk}/lib/libc/minimal/include"
             "{sdk}/lib/libc/common/include"
             "include"]
   :imacros ["{sdk}/include/zephyr/toolchain/zephyr_stdint.h"]
   :defines ["KERNEL" "__ZEPHYR__=1" "__ZEPHYR_SUPERVISOR__" "K_HEAP_MEM_POOL_SIZE=CONFIG_HEAP_MEM_POOL_SIZE"]
   :flags ["-std" "gnu11" "--gcc-version" "13.2.0" "-nostdinc" "-ffreestanding"
           "-fno-common" "-fno-strict-aliasing" "-ffunction-sections" "-fdata-sections"
           "-fno-asynchronous-unwind-tables"]
   :ignore [:spatial :temporal]
   :offsets-from "{sdk}/arch/riscv/core/offsets/offsets.c"
   :isr-tables true
   :strerror-from "{sdk}/lib/libc/minimal/include/errno.h"
   :syscall-headers ["{sdk}/include/zephyr/kernel.h"
                     "{sdk}/include/zephyr/device.h"
                     "{sdk}/include/zephyr/drivers/uart.h"
                     "{sdk}/include/zephyr/drivers/entropy.h"
                     "{sdk}/include/zephyr/sys/errno_private.h"
                     "{sdk}/include/zephyr/sys/mutex.h"
                     "{sdk}/include/zephyr/sys/atomic_c.h"
                     "{sdk}/include/zephyr/sys/libc-hooks.h"
                     "{sdk}/include/zephyr/sys/kobject.h"
                     "{sdk}/include/zephyr/sys/time_units.h"
                     "{sdk}/include/zephyr/sys/fdtable.h"
                     "{sdk}/include/zephyr/logging/log_ctrl.h"
                     "{sdk}/include/zephyr/logging/log_msg.h"
                     "{sdk}/include/zephyr/random/random.h"
                     "{sdk}/include/zephyr/arch/riscv/error.h"
                     "{sdk}/include/zephyr/fatal.h"]
   :version {:major 4 :minor 1 :patch 99 :tweak 0 :build "3910bda93c42"}
   :kconfig {:CONFIG_64BIT true
             :CONFIG_LITTLE_ENDIAN true
             :CONFIG_ARCH "riscv"
             :CONFIG_ARCH_IS_SET true
             :CONFIG_RISCV true
             :CONFIG_RISCV_PRIVILEGED true
             :CONFIG_RISCV_GP true
             :CONFIG_RISCV_SOC_HAS_GP_RELATIVE_ADDRESSING true
             :CONFIG_RISCV_HAS_PLIC true
             :CONFIG_RISCV_HART_MASK -1
             :CONFIG_RISCV_ISA_RV64I true
             :CONFIG_RISCV_ISA_EXT_M true
             :CONFIG_RISCV_ISA_EXT_A true
             :CONFIG_RISCV_ISA_EXT_C true
             :CONFIG_RISCV_ISA_EXT_ZICSR true
             :CONFIG_RISCV_ISA_EXT_ZIFENCEI true
             :CONFIG_RISCV_ISA_EXT_ZAAMO true
             :CONFIG_RISCV_ISA_EXT_ZLRSC true
             :CONFIG_RISCV_GENERIC_TOOLCHAIN true
             :CONFIG_RISCV_SOC_INTERRUPT_INIT true
             :CONFIG_RISCV_MCAUSE_EXCEPTION_MASK #x7FFFFFFFFFFFFFFF
             :CONFIG_RISCV_RESERVED_IRQ_ISR_TABLES_OFFSET 0
             :CONFIG_RISCV_TRAP_HANDLER_ALIGNMENT 4
             :CONFIG_RISCV_MACHINE_TIMER true
             :CONFIG_RISCV_MACHINE_TIMER_SYSTEM_CLOCK_DIVIDER 0
             :CONFIG_RV_BOOT_HART 0
             :CONFIG_CHERI true
             :CONFIG_RISCV_ISA_ZCHERIPURECAP_ABI true
             :CONFIG_ISR_TABLE_USE_SYMBOLS true
             :CONFIG_INCLUDE_RESET_VECTOR true
             :CONFIG_GEN_ISR_TABLES true
             :CONFIG_GEN_SW_ISR_TABLE true
             :CONFIG_GEN_IRQ_START_VECTOR 0
             :CONFIG_NUM_IRQS 1036
             :CONFIG_MULTI_LEVEL_INTERRUPTS true
             :CONFIG_1ST_LEVEL_INTERRUPT_BITS 8
             :CONFIG_2ND_LEVEL_INTERRUPTS true
             :CONFIG_2ND_LEVEL_INTERRUPT_BITS 11
             :CONFIG_3RD_LEVEL_INTERRUPT_BITS 8
             :CONFIG_NUM_2ND_LEVEL_AGGREGATORS 1
             :CONFIG_MAX_IRQ_PER_AGGREGATOR 1024
             :CONFIG_2ND_LVL_ISR_TBL_OFFSET 12
             :CONFIG_2ND_LVL_INTR_00_OFFSET 11
             :CONFIG_2ND_LVL_INTR_01_OFFSET 0
             :CONFIG_2ND_LVL_INTR_02_OFFSET 0
             :CONFIG_2ND_LVL_INTR_03_OFFSET 0
             :CONFIG_2ND_LVL_INTR_04_OFFSET 0
             :CONFIG_2ND_LVL_INTR_05_OFFSET 0
             :CONFIG_2ND_LVL_INTR_06_OFFSET 0
             :CONFIG_2ND_LVL_INTR_07_OFFSET 0
             :CONFIG_PLIC true
             :CONFIG_INTC_INIT_PRIORITY 40
             :CONFIG_ARCH_SW_ISR_TABLE_ALIGN 4
             :CONFIG_ARCH_IRQ_VECTOR_TABLE_ALIGN 256
             :CONFIG_ROM_START_OFFSET 0
             :CONFIG_ROM_END_OFFSET 0
             :CONFIG_KERNEL_ENTRY "__start"
             :CONFIG_MP_MAX_NUM_CPUS 1
             :CONFIG_MULTITHREADING true
             :CONFIG_MAIN_STACK_SIZE 4096
             :CONFIG_IDLE_STACK_SIZE 2048
             :CONFIG_ISR_STACK_SIZE 2048
             :CONFIG_SYSTEM_WORKQUEUE_STACK_SIZE 2048
             :CONFIG_SYSTEM_WORKQUEUE_PRIORITY -1
             :CONFIG_NUM_COOP_PRIORITIES 16
             :CONFIG_NUM_PREEMPT_PRIORITIES 15
             :CONFIG_NUM_METAIRQ_PRIORITIES 0
             :CONFIG_MAIN_THREAD_PRIORITY 0
             :CONFIG_COOP_ENABLED true
             :CONFIG_PREEMPT_ENABLED true
             :CONFIG_PRIORITY_CEILING -127
             :CONFIG_THREAD_STACK_INFO true
             :CONFIG_STACK_SENTINEL true
             :CONFIG_SCHED_SIMPLE true
             :CONFIG_WAITQ_SIMPLE true
             :CONFIG_USE_SWITCH true
             :CONFIG_USE_SWITCH_SUPPORTED true
             :CONFIG_TIMESLICING true
             :CONFIG_TIMESLICE_SIZE 20
             :CONFIG_TIMESLICE_PRIORITY 0
             :CONFIG_TICKLESS_KERNEL true
             :CONFIG_TICKLESS_CAPABLE true
             :CONFIG_SYS_CLOCK_EXISTS true
             :CONFIG_TIMEOUT_64BIT true
             :CONFIG_SYS_CLOCK_MAX_TIMEOUT_DAYS 365
             :CONFIG_SYSTEM_CLOCK_INIT_PRIORITY 0
             :CONFIG_TIMER_HAS_64BIT_CYCLE_COUNTER true
             :CONFIG_TIMER_RANDOM_INITIAL_STATE 123456789
             :CONFIG_ARCH_SUPPORTS_ROM_START true
             :CONFIG_ARCH_SUPPORTS_EMPTY_IRQ_SPURIOUS true
             :CONFIG_TOOLCHAIN_SUPPORTS_STATIC_INIT_GNU true
             :CONFIG_TOOLCHAIN_SUPPORTS_VLA_IN_STATEMENTS true
             :CONFIG_NEED_LIBC_MEM_PARTITION true
             :CONFIG_ERRNO true
             :CONFIG_EXCEPTION_DEBUG true
             :CONFIG_BOOT_BANNER true
             :CONFIG_BOOT_BANNER_STRING "Booting Zephyr OS build"
             :CONFIG_BOOT_DELAY 0
             :CONFIG_BARRIER_OPERATIONS_BUILTIN true
             :CONFIG_ATOMIC_OPERATIONS_BUILTIN true
             :CONFIG_NUM_MBOX_ASYNC_MSGS 10
             :CONFIG_HEAP_MEM_POOL_SIZE 0
             :CONFIG_KERNEL_MEM_POOL true
             :CONFIG_KERNEL_INIT_PRIORITY_OBJECTS 30
             :CONFIG_KERNEL_INIT_PRIORITY_LIBC 35
             :CONFIG_KERNEL_INIT_PRIORITY_DEFAULT 40
             :CONFIG_KERNEL_INIT_PRIORITY_DEVICE 50
             :CONFIG_APPLICATION_INIT_PRIORITY 90
             :CONFIG_CONSOLE true
             :CONFIG_CONSOLE_HAS_DRIVER true
             :CONFIG_CONSOLE_INPUT_MAX_LINE_LEN 128
             :CONFIG_CONSOLE_INIT_PRIORITY 60
             :CONFIG_UART_CONSOLE true
             :CONFIG_SERIAL true
             :CONFIG_SERIAL_HAS_DRIVER true
             :CONFIG_SERIAL_SUPPORT_INTERRUPT true
             :CONFIG_SERIAL_INIT_PRIORITY 50
             :CONFIG_UART_NS16550 true
             :CONFIG_UART_NS16550_VARIANT_NS16550 true
             :CONFIG_UART_USE_RUNTIME_CONFIGURE true
             :CONFIG_EARLY_CONSOLE true
             :CONFIG_PRINTK true
             :CONFIG_STDOUT_CONSOLE true
             :CONFIG_MINIMAL_LIBC_SUPPORTED true
             :CONFIG_MINIMAL_LIBC true
             :CONFIG_MINIMAL_LIBC_NON_REENTRANT_FUNCTIONS true
             :CONFIG_MINIMAL_LIBC_LL_PRINTF true
             :CONFIG_MINIMAL_LIBC_TIME true
             :CONFIG_MINIMAL_LIBC_OPTIMIZE_STRING_FOR_SIZE true
             :CONFIG_COMMON_LIBC_MALLOC_ARENA_SIZE 0
             :CONFIG_COMMON_LIBC_ABORT true
             :CONFIG_COMMON_LIBC_ASCTIME true
             :CONFIG_COMMON_LIBC_ASCTIME_R true
             :CONFIG_COMMON_LIBC_CTIME true
             :CONFIG_COMMON_LIBC_CTIME_R true
             :CONFIG_COMMON_LIBC_GMTIME_R true
             :CONFIG_COMMON_LIBC_LOCALTIME_R_UTC true
             :CONFIG_COMMON_LIBC_MALLOC true
             :CONFIG_COMMON_LIBC_CALLOC true
             :CONFIG_COMMON_LIBC_REALLOCARRAY true
             :CONFIG_COMMON_LIBC_STRNLEN true
             :CONFIG_SYS_HEAP_ALLOC_LOOPS 3
             :CONFIG_SYS_HEAP_ARRAY_SIZE 0
             :CONFIG_CBPRINTF_COMPLETE true
             :CONFIG_CBPRINTF_FULL_INTEGRAL true
             :CONFIG_CBPRINTF_N_SPECIFIER true
             :CONFIG_CBPRINTF_CONVERT_CHECK_PTR true
             :CONFIG_RING_BUFFER true
             :CONFIG_ASSERT_VERBOSE true
             :CONFIG_RUNTIME_ERROR_CHECKS true
             :CONFIG_STD_C11 true
             :CONFIG_GNU_C_EXTENSIONS true
             :CONFIG_TOOLCHAIN_SUPPORTS_GNU_EXTENSIONS true
             :CONFIG_TOOLCHAIN_CAP_SUPPORTS_GNU_EXTENSIONS true
             :CONFIG_COMPILER_FREESTANDING true
             :CONFIG_ENFORCE_ZEPHYR_STDINT true
             :CONFIG_LINKER_ITERABLE_SUBALIGN 16
             :CONFIG_LINKER_LAST_SECTION_ID true
             :CONFIG_LINKER_LAST_SECTION_ID_PATTERN #xE015E015
             :CONFIG_KERNEL_BIN_NAME "zephyr"}
   :link {:entry "__start"
          :gc true
          :no-relax true
          :section-start {:rom_start #x80000000}
          :align {:rom_start 16
                  :text 4
                  :text.1 4
                  :device_area 16
                  :sw_isr_table 4
                  :k_p4wq_initparam_area 16
                  :_static_thread_data_area 16
                  :uart_driver_api_area 16
                  :rodata 4
                  :bss 4
                  :datas 4
                  :k_timer_area 16
                  :k_mem_slab_area 16
                  :k_heap_area 16
                  :k_mutex_area 16
                  :k_stack_area 16
                  :k_msgq_area 16
                  :k_mbox_area 16
                  :k_pipe_area 16
                  :k_sem_area 16
                  :k_event_area 16
                  :k_queue_area 16
                  :k_fifo_area 16
                  :k_lifo_area 16
                  :k_condvar_area 16}
          :groups [{:out "rom_start" :pattern ".vectors.*" :keep true}
                   {:out "reset" :pattern ".reset.*" :keep true}
                   {:out "exceptions" :pattern ".exception.entry.*" :keep true}
                   {:out "exceptions" :pattern ".exception.other.*"}
                   {:out "text.1" :pattern ".text"}
                   {:out "text.1" :pattern ".text.*"}
                   {:out "text.1" :pattern ".gnu.linkonce.t.*"}
                   {:out "initlevel"   :pattern ".z_init_EARLY_P_?_*"          :sort true :keep true}
                   {:out "initlevel"   :pattern ".z_init_EARLY_P_??_*"         :sort true :keep true}
                   {:out "initlevel"   :pattern ".z_init_EARLY_P_???_*"        :sort true :keep true}
                   {:out "initlevel.1" :pattern ".z_init_PRE_KERNEL_1_P_?_*"   :sort true :keep true}
                   {:out "initlevel.1" :pattern ".z_init_PRE_KERNEL_1_P_??_*"  :sort true :keep true}
                   {:out "initlevel.1" :pattern ".z_init_PRE_KERNEL_1_P_???_*" :sort true :keep true}
                   {:out "initlevel.2" :pattern ".z_init_PRE_KERNEL_2_P_?_*"   :sort true :keep true}
                   {:out "initlevel.2" :pattern ".z_init_PRE_KERNEL_2_P_??_*"  :sort true :keep true}
                   {:out "initlevel.2" :pattern ".z_init_PRE_KERNEL_2_P_???_*" :sort true :keep true}
                   {:out "initlevel.3" :pattern ".z_init_POST_KERNEL_P_?_*"    :sort true :keep true}
                   {:out "initlevel.3" :pattern ".z_init_POST_KERNEL_P_??_*"   :sort true :keep true}
                   {:out "initlevel.3" :pattern ".z_init_POST_KERNEL_P_???_*"  :sort true :keep true}
                   {:out "initlevel.4" :pattern ".z_init_APPLICATION_P_?_*"    :sort true :keep true}
                   {:out "initlevel.4" :pattern ".z_init_APPLICATION_P_??_*"   :sort true :keep true}
                   {:out "initlevel.4" :pattern ".z_init_APPLICATION_P_???_*"  :sort true :keep true}
                   {:out "initlevel.5" :pattern ".z_init_SMP_P_?_*"            :sort true :keep true}
                   {:out "initlevel.5" :pattern ".z_init_SMP_P_??_*"           :sort true :keep true}
                   {:out "initlevel.5" :pattern ".z_init_SMP_P_???_*"          :sort true :keep true}
                   {:out "device_area" :pattern "._device.static.*_?_*"        :sort true :keep true}
                   {:out "device_area" :pattern "._device.static.*_??_*"       :sort true :keep true}
                   {:out "device_area" :pattern "._device.static.*_???_*"      :sort true :keep true}
                   {:out "device_area" :pattern "._device.static.*_????_*"     :sort true :keep true}
                   {:out "device_area" :pattern "._device.static.*_?????_*"   :sort true :keep true}
                   {:out "sw_isr_table" :pattern ".gnu.linkonce.sw_isr_table*" :keep true}
                   {:out "app_shmem_regions" :pattern ".app_regions.*"         :sort true :keep true}
                   {:out "k_p4wq_initparam_area" :pattern "._k_p4wq_initparam.static.*" :sort true :keep true}
                   {:out "_static_thread_data_area" :pattern ".__static_thread_data.static.*" :sort true :keep true}
                   {:out "device_deps" :pattern ".__device_deps_pass2*"        :sort true :keep true}
                   {:out "uart_driver_api_area" :pattern "._uart_driver_api.static.*" :sort true :keep true}
                   {:out "init_array" :pattern ".init_array.*" :keep true}
                   {:out "init_array" :pattern ".init_array" :keep true}
                   {:out "symbol_to_keep" :pattern ".symbol_to_keep*" :sort true :keep true}
                   {:out "rodata" :pattern ".srodata"}
                   {:out "rodata" :pattern ".srodata.*"}
                   {:out "rodata" :pattern ".rodata"}
                   {:out "rodata" :pattern ".rodata.*"}
                   {:out "rodata" :pattern ".gnu.linkonce.r.*"}
                   {:out "rodata" :pattern ".sdata2.*"}
                   {:out "bss" :pattern ".sbss"}
                   {:out "bss" :pattern ".sbss.*"}
                   {:out "bss" :pattern ".bss"}
                   {:out "bss" :pattern ".bss.*"}
                   {:out "bss" :pattern "COMMON"}
                   {:out "noinit" :pattern ".noinit"}
                   {:out "noinit" :pattern ".noinit.*"}
                   {:out "datas" :pattern ".data"}
                   {:out "datas" :pattern ".data.*"}
                   {:out "datas" :pattern ".sdata"}
                   {:out "datas" :pattern ".sdata.*"}
                   {:out "device_states" :pattern ".z_devstate" :keep true}
                   {:out "device_states" :pattern ".z_devstate.*" :keep true}
                   {:out "k_timer_area" :pattern "._k_timer.static.*" :sort true}
                   {:out "k_mem_slab_area" :pattern "._k_mem_slab.static.*" :sort true}
                   {:out "k_heap_area" :pattern "._k_heap.static.*" :sort true}
                   {:out "k_mutex_area" :pattern "._k_mutex.static.*" :sort true}
                   {:out "k_stack_area" :pattern "._k_stack.static.*" :sort true}
                   {:out "k_msgq_area" :pattern "._k_msgq.static.*" :sort true}
                   {:out "k_mbox_area" :pattern "._k_mbox.static.*" :sort true}
                   {:out "k_pipe_area" :pattern "._k_pipe.static.*" :sort true}
                   {:out "k_sem_area" :pattern "._k_sem.static.*" :sort true}
                   {:out "k_event_area" :pattern "._k_event.static.*" :sort true}
                   {:out "k_queue_area" :pattern "._k_queue.static.*" :sort true}
                   {:out "k_fifo_area" :pattern "._k_fifo.static.*" :sort true}
                   {:out "k_lifo_area" :pattern "._k_lifo.static.*" :sort true}
                   {:out "k_condvar_area" :pattern "._k_condvar.static.*" :sort true}]
          :defines {:__rom_region_start #x80000000
                    :__rom_start_address "__start_rom_start"
                    :__text_region_start "__start_text.1"
                    :__text_region_end "__start_initlevel"
                    :__rodata_region_start "__start_initlevel"
                    :__init_start "__start_initlevel"
                    :__init_EARLY_start "__start_initlevel"
                    :__init_PRE_KERNEL_1_start "__start_initlevel.1"
                    :__init_PRE_KERNEL_2_start "__start_initlevel.2"
                    :__init_POST_KERNEL_start "__start_initlevel.3"
                    :__init_APPLICATION_start "__start_initlevel.4"
                    :__init_SMP_start "__start_initlevel.5"
                    :__init_end "__stop_initlevel.5"
                    :_device_list_start "__start_device_area"
                    :_device_list_end "__stop_device_area"
                    :__app_shmem_regions_start "__start_app_shmem_regions"
                    :__app_shmem_regions_end "__stop_app_shmem_regions"
                    :_k_p4wq_initparam_list_start "__start_k_p4wq_initparam_area"
                    :_k_p4wq_initparam_list_end "__stop_k_p4wq_initparam_area"
                    :__static_thread_data_list_start "__start__static_thread_data_area"
                    :__static_thread_data_list_end "__stop__static_thread_data_area"
                    :__device_deps_start "__start_device_deps"
                    :__device_deps_end "__stop_device_deps"
                    :_uart_driver_api_list_start "__start_uart_driver_api_area"
                    :_uart_driver_api_list_end "__stop_uart_driver_api_area"
                    :__zephyr_init_array_start "__start_init_array"
                    :__zephyr_init_array_end "__stop_init_array"
                    :__symbol_to_keep_start "__start_symbol_to_keep"
                    :__symbol_to_keep_end "__stop_symbol_to_keep"
                    :__rodata_region_end "__stop_rodata"
                    :__rom_region_end "__stop_rodata"
                    :__rom_region_size "__rom_region_end-__rom_region_start"
                    :_image_ram_start "__start_bss"
                    :__bss_start "__start_bss"
                    :__kernel_ram_start "__start_bss"
                    :__bss_end "__stop_bss"
                    :__data_region_start "__start_datas"
                    :__data_start "__start_datas"
                    :__data_end "__stop_datas"
                    :__data_size "__data_end-__data_start"
                    :__data_load_start "__start_datas"
                    :__data_region_load_start "__start_datas"
                    :__global_pointer$ "__start_datas"
                    :__device_states_start "__start_device_states"
                    :__device_states_end "__stop_device_states"
                    :_k_timer_list_start "__start_k_timer_area"
                    :_k_timer_list_end "__stop_k_timer_area"
                    :_k_mem_slab_list_start "__start_k_mem_slab_area"
                    :_k_mem_slab_list_end "__stop_k_mem_slab_area"
                    :_k_heap_list_start "__start_k_heap_area"
                    :_k_heap_list_end "__stop_k_heap_area"
                    :_k_mutex_list_start "__start_k_mutex_area"
                    :_k_mutex_list_end "__stop_k_mutex_area"
                    :_k_stack_list_start "__start_k_stack_area"
                    :_k_stack_list_end "__stop_k_stack_area"
                    :_k_msgq_list_start "__start_k_msgq_area"
                    :_k_msgq_list_end "__stop_k_msgq_area"
                    :_k_mbox_list_start "__start_k_mbox_area"
                    :_k_mbox_list_end "__stop_k_mbox_area"
                    :_k_pipe_list_start "__start_k_pipe_area"
                    :_k_pipe_list_end "__stop_k_pipe_area"
                    :_k_sem_list_start "__start_k_sem_area"
                    :_k_sem_list_end "__stop_k_sem_area"
                    :_k_event_list_start "__start_k_event_area"
                    :_k_event_list_end "__stop_k_event_area"
                    :_k_queue_list_start "__start_k_queue_area"
                    :_k_queue_list_end "__stop_k_queue_area"
                    :_k_fifo_list_start "__start_k_fifo_area"
                    :_k_fifo_list_end "__stop_k_fifo_area"
                    :_k_lifo_list_start "__start_k_lifo_area"
                    :_k_lifo_list_end "__stop_k_lifo_area"
                    :_k_condvar_list_start "__start_k_condvar_area"
                    :_k_condvar_list_end "__stop_k_condvar_area"
                    :__data_region_end "__stop_k_condvar_area"
                    :__kernel_ram_end "__stop_k_condvar_area"
                    :__kernel_ram_size "__kernel_ram_end-__kernel_ram_start"
                    :_image_ram_end "__start_.last_ram_section"
                    :_image_ram_size "_image_ram_end-_image_ram_start"
                    :_end "__start_.last_ram_section"
                    :z_mapped_end "__start_.last_ram_section"}
          :discard [".eh_frame" ".note.GNU-stack" ".intList" ".intList.*" ".irq_info*"]
          :order ["rom_start" "reset" "exceptions" "text" "text.1"
                  "initlevel" "initlevel.1" "initlevel.2" "initlevel.3" "initlevel.4" "initlevel.5"
                  "device_area" "sw_isr_table" "app_shmem_regions" "k_p4wq_initparam_area"
                  "_static_thread_data_area" "device_deps" "uart_driver_api_area" "init_array"
                  "symbol_to_keep" "rodata" "bss" "noinit" "datas" "device_states"
                  "k_timer_area" "k_mem_slab_area" "k_heap_area" "k_mutex_area" "k_stack_area"
                  "k_msgq_area" "k_mbox_area" "k_pipe_area" "k_sem_area" "k_event_area"
                  "k_queue_area" "k_fifo_area" "k_lifo_area" "k_condvar_area"
                  ".got" "__cap_relocs" ".last_ram_section"]}})
