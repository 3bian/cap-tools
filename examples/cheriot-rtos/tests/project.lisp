;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(project cheriot-test-suite
  {:include ["../cheriot-rtos.lisp"]})

(compartment test_runner
  {:needs [extra_compiles_test preflight_test global_constructors_test]
   :sources ["{sdk}/../tests/test-runner.cc"
             {:path "{sdk}/../tests/test-version.cc"
              :flags ["-DCHERIOT_RTOS_GIT_DESCRIPTION=\"431ade08\""]}
             "{sdk}/../tests/global_constructors-test.cc"]})

(compartment ccompile_test
  {:sources ["{sdk}/../tests/ccompile-test.c"
             {:path "{sdk}/../tests/ccompile-freertos-test.c"
              :flags ["-DCHERIOT_CUSTOM_DEFAULT_MALLOC_CAPABILITY"
                      "-DCHERIOT_EXPOSE_FREERTOS_SEMAPHORE"]}
             {:path "{sdk}/../tests/ccompile-freertos-test.c"
              :flags ["-DCHERIOT_CUSTOM_DEFAULT_MALLOC_CAPABILITY"
                      "-DCHERIOT_EXPOSE_FREERTOS_MUTEX"]}
             {:path "{sdk}/../tests/ccompile-freertos-test.c"
              :flags ["-DCHERIOT_CUSTOM_DEFAULT_MALLOC_CAPABILITY"
                      "-DCHERIOT_EXPOSE_FREERTOS_RECURSIVE_MUTEX"]}
             {:path "{sdk}/../tests/ccompile-freertos-test.c"
              :flags ["-DCHERIOT_CUSTOM_DEFAULT_MALLOC_CAPABILITY"
                      "-DCHERIOT_EXPOSE_FREERTOS_SEMAPHORE" "-DCHERIOT_EXPOSE_FREERTOS_MUTEX"
                      "-DCHERIOT_EXPOSE_FREERTOS_RECURSIVE_MUTEX"]}]})

(compartment debug_cxx_test {:sources ["{sdk}/../tests/debug_cxx-test.cc"]})

(compartment debug_c_test {:sources ["{sdk}/../tests/debug_c-test.c"]})

(compartment mmio_test {:sources ["{sdk}/../tests/mmio-test.cc"]})

(compartment unwind_cleanup_test
  {:sources ["{sdk}/../tests/unwind_cleanup-test.cc" "{sdk}/lib/unwind_error_handler/unwind.S"]})

(compartment softfloat_test {:needs [softfloat], :sources ["{sdk}/../tests/softfloat-test.cc"]})

(compartment stdio_test {:needs [stdio], :sources ["{sdk}/../tests/stdio-test.cc"]})

(compartment bigdata_test {:sources ["{sdk}/../tests/bigdata-test.cc"]})

(compartment static_sealing_inner {:sources ["{sdk}/../tests/static_sealing_inner.cc"]})

(compartment static_sealing_test {:sources ["{sdk}/../tests/static_sealing-test.cc"]})

(compartment crash_recovery_inner {:sources ["{sdk}/../tests/crash_recovery_inner.cc"]})

(compartment crash_recovery_outer {:sources ["{sdk}/../tests/crash_recovery_outer.cc"]})

(compartment crash_recovery_test {:sources ["{sdk}/../tests/crash_recovery-test.cc"]})

(compartment compartment_calls_inner {:sources ["{sdk}/../tests/compartment_calls_inner.cc"]})

(compartment compartment_calls_test {:sources ["{sdk}/../tests/compartment_calls-test.cc"]})

(compartment check_pointer_test {:sources ["{sdk}/../tests/check_pointer-test.cc"]})

(compartment misc_test
  {:needs [string strtol]
   :shared-objects [{:name exampleK, :size 1024} {:name test_word, :size 4}]
   :sources ["{sdk}/../tests/misc-test.cc"]})

(compartment stack_integrity_thread {:sources ["{sdk}/../tests/stack_integrity_thread.cc"]})

(compartment stack_test {:sources ["{sdk}/../tests/stack-test.cc"]})

(compartment thread_pool_test {:needs [cxxrt], :sources ["{sdk}/../tests/thread_pool-test.cc"]})

(compartment queue_test {:sources ["{sdk}/../tests/queue-test.cc"]})

(compartment futex_test {:sources ["{sdk}/../tests/futex-test.cc"]})

(compartment locks_test {:needs [cxxrt], :sources ["{sdk}/../tests/locks-test.cc"]})

(compartment list_test {:sources ["{sdk}/../tests/list-test.cc"]})

(compartment eventgroup_test
  {:needs [cxxrt event_group], :sources ["{sdk}/../tests/eventgroup-test.cc"]})

(compartment multiwaiter_test {:needs [cxxrt], :sources ["{sdk}/../tests/multiwaiter-test.cc"]})

(compartment allocator_test {:needs [cxxrt], :sources ["{sdk}/../tests/allocator-test.cc"]})

(compartment rust_test {:sources ["{sdk}/../tests/rust-test.cc" "{sdk}/../tests/rust-test.rs"]})

(compartment bitpacks_test {:sources ["{sdk}/../tests/bitpacks-test.cc"]})

(compartment time_test {:needs [time], :sources ["{sdk}/../tests/time-test.cc"]})

(library extra_compiles_test {:needs [atomic_fixed], :sources []})

(library preflight_test {:sources []})

(library global_constructors_test {:sources []})

(firmware test-suite
  (let [tests
        [{:name debug_cxx, :compartment debug_cxx_test, :title "Debug helpers (C++)"}
         {:name debug_c, :compartment debug_c_test, :title "Debug helpers (C)"}
         {:name mmio, :compartment mmio_test, :title "MMIO"}
         {:name unwind_cleanup, :compartment unwind_cleanup_test, :title "Unwind cleanup"}
         {:name softfloat, :compartment softfloat_test}
         {:name stdio, :compartment stdio_test}
         {:name static_sealing, :compartment static_sealing_test, :title "Static sealing"}
         {:name crash_recovery, :compartment crash_recovery_test, :title "Crash recovery"}
         {:name compartment_calls, :compartment compartment_calls_test}
         {:name check_pointer, :compartment check_pointer_test}
         {:name misc, :compartment misc_test}
         {:name stack, :compartment stack_test, :title "Switcher stack handling"}
         {:name thread_pool, :compartment thread_pool_test, :title "Thread pool"}
         {:name global_constructors, :compartment test_runner, :absorbed true}
         {:name queue, :compartment queue_test, :title "Queue"}
         {:name futex, :compartment futex_test, :title "Futex"}
         {:name locks, :compartment locks_test, :title "Locks"}
         {:name list, :compartment list_test, :title "List"}
         {:name eventgroup, :compartment eventgroup_test, :title "Event groups"}
         {:name multiwaiter, :compartment multiwaiter_test, :title "Multiwaiter"}
         {:name allocator, :compartment allocator_test, :title "Allocator"}
         {:name rust, :compartment rust_test, :title "Rust"}
         {:name bitpacks, :compartment bitpacks_test}
         {:name time, :compartment time_test}]]
    {:libraries [debug freestanding]
     :compartments (concat [thread_pool ccompile_test static_sealing_inner crash_recovery_inner
                            crash_recovery_outer compartment_calls_inner stack_integrity_thread
                            message_queue]
                           (for [t tests] (get t :compartment)))
     :tests (concat tests
                    [{:name ccompile, :enabled-only true}
                     {:name extra_compiles, :enabled-only true}
                     {:name preflight, :enabled-only true}])
     :threads [{:name test-runner, :compartment test_runner, :entry run_tests, :priority 3,
                :stack-size 2048, :trusted-stack-frames 9}
               {:name thread-pool-1, :compartment thread_pool, :entry thread_pool_run,
                :priority 2, :stack-size 1536, :trusted-stack-frames 8}
               {:name thread-pool-2, :compartment thread_pool, :entry thread_pool_run,
                :priority 1, :stack-size 1536, :trusted-stack-frames 8}]}))
