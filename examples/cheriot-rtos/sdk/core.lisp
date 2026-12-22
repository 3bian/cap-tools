;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(compartment allocator
  {:role :allocator
   :needs [locks compartment_helpers]
   :defines ["DEBUG_ALLOCATOR=DebugLevel::None" "CHERIOT_STACK_CHECKS_ALLOCATOR=false" "HEAP_RENDER=false"]
   :shared-objects [{:name allocator_epoch, :size 4}
                    {:name allocator_hazard_pointers, :size-per-thread 16}]
   :sources ["{sdk}/core/allocator/main.cc"]})

(compartment software_revoker
  {:role :software-revoker
   :sources ["{sdk}/core/software_revoker/revoker.cc"]})

(library token_library
  {:role :token-library
   :sources ["{sdk}/core/token_library/token_unseal.S"]})

(compartment scheduler
  {:role :scheduler
   :needs [locks crt atomic1 compartment_helpers]
   :defines ["DEBUG_SCHEDULER=false" "CHERIOT_STACK_CHECKS_SCHEDULER=false"
             "SCHEDULER_ACCOUNTING=false" "SCHEDULER_MULTIWAITER=true"]
   :sources ["{sdk}/core/scheduler/main.cc"]})

(library switcher
  {:role :switcher
   :sources ["{sdk}/core/switcher/entry.S"]})

(library loader
  {:role :loader
   :defines ["CHERIOT_AVOID_CAPRELOCS" "DEBUG_LOADER=false"]
   :sources ["{sdk}/core/loader/boot.S" "{sdk}/core/loader/boot.cc"]})

(library freestanding
  {:sources ["{sdk}/lib/freestanding/memcmp.c" "{sdk}/lib/freestanding/memcpy.c"
             "{sdk}/lib/freestanding/memset.c" "{sdk}/lib/freestanding/compat.S"]})

(library debug
  {:defines ["CHERIOT_NO_FLOAT_PRINTING" "CHERIOT_NO_DOUBLE_PRINTING"]
   :sources ["{sdk}/lib/debug/debug.cc"]})

(library locks
  {:needs [atomic4]
   :defines ["DEBUG_LOCKS=false"]
   :sources ["{sdk}/lib/locks/locks.cc" "{sdk}/lib/locks/semaphore.cc"
             "{sdk}/lib/locks/barrier.cc" "{sdk}/lib/locks/condition_variable.cc"
             "{sdk}/lib/locks/once.cc"]})

(library compartment_helpers
  {:sources ["{sdk}/lib/compartment_helpers/claim_fast.cc"
             "{sdk}/lib/compartment_helpers/check_pointer.cc"
             "{sdk}/lib/compartment_helpers/timeout.cc"
             "{sdk}/lib/compartment_helpers/polling.cc"]})

(library crt
  {:sources ["{sdk}/lib/crt/arith64.c"]})

(library atomic1 {:sources ["{sdk}/lib/atomic/atomic1.cc"]})
(library atomic2 {:sources ["{sdk}/lib/atomic/atomic2.cc"]})
(library atomic4 {:sources ["{sdk}/lib/atomic/atomic4.cc"]})
(library atomic8 {:sources ["{sdk}/lib/atomic/atomic8.cc"]})
(library atomiccap {:sources ["{sdk}/lib/atomic/atomiccap.cc"]})

(library atomic
  {:needs [atomic1 atomic2 atomic4 atomic8 atomiccap]
   :sources ["{sdk}/lib/atomic/atomicn.cc"]})
