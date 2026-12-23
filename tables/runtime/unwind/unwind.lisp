;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(ns runtime.unwind)

(def ^:const _URC_NO_REASON i32 0)
(def ^:const _URC_FOREIGN_EXCEPTION_CAUGHT i32 1)
(def ^:const _URC_FATAL_PHASE2_ERROR i32 2)
(def ^:const _URC_FATAL_PHASE1_ERROR i32 3)
(def ^:const _URC_NORMAL_STOP i32 4)
(def ^:const _URC_END_OF_STACK i32 5)
(def ^:const _URC_HANDLER_FOUND i32 6)
(def ^:const _URC_INSTALL_CONTEXT i32 7)
(def ^:const _URC_CONTINUE_UNWIND i32 8)

(def ^:const _UA_SEARCH_PHASE i32 1)
(def ^:const _UA_CLEANUP_PHASE i32 2)
(def ^:const _UA_HANDLER_FRAME i32 4)
(def ^:const _UA_FORCE_UNWIND i32 8)

(record UnwindException {:repr :c}
  [exception_class u64,
    payload usize,
    lsda usize,
    landing_pad usize,
    selector i32])

(record CallSite {:repr :c}
  [start_offset u32,
    length u32,
    landing_pad u32,
    action u32])

(def ^:mut active_exception UnwindException
  (make UnwindException {:exception_class 0, :payload 0, :lsda 0, :landing_pad 0, :selector 0}))
(def ^:mut active_in_flight bool false)

(defn unwind_abort {:private true} [] never
  (unsafe {:safety "fatal unwind trap (T09)"}
    (asm [] (addi t0 zero 9) (ebreak)))
  (unreachable))

(defn __cap_eh_personality {:abi :c}
  [version i32, actions i32, exn_class u64, exn (ptr UnwindException), ctx usize] i32
  (let [_ version, _ exn_class, _ ctx]
    (if (eq exn nil)
      _URC_FATAL_PHASE1_ERROR
      (let [lpad (the usize (field (deref exn) landing_pad))]
        (if (eq lpad 0)
          _URC_CONTINUE_UNWIND
          (if (ne (and actions _UA_SEARCH_PHASE) 0)
            _URC_HANDLER_FOUND
            _URC_INSTALL_CONTEXT))))))

(defn _Unwind_RaiseException {:abi :c} [exn (ptr UnwindException)] i32
  (if (eq exn nil)
    _URC_FATAL_PHASE1_ERROR
    (let [lpad (the usize (field (deref exn) landing_pad))]
      (if (eq lpad 0)
        _URC_END_OF_STACK
        _URC_INSTALL_CONTEXT))))

(defn _Unwind_Resume {:abi :c} [exn (ptr UnwindException)] never
  (let [_ (_Unwind_RaiseException exn)]
    (unwind_abort)))

(defn __cap_throw {:abi :c} [payload usize] never
  (set! (field active_exception exception_class) 0x4341504c49535000)
  (set! (field active_exception payload) payload)
  (set! (field active_exception selector) 1)
  (set! active_in_flight true)
  (let [_ (_Unwind_RaiseException (addr-of active_exception))]
    (unwind_abort)))

(defn __cap_rethrow {:abi :c} [] never
  (if (not active_in_flight)
    (unwind_abort)
    (let [_ (_Unwind_RaiseException (addr-of active_exception))]
      (unwind_abort))))

(defn __cap_panic {:abi :c} [payload usize] never
  (__cap_throw payload))
