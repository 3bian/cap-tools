;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(attribute compartment
  {:spellings ["cheri_compartment" "cheriot_compartment"] :on :function :arguments [:text] :lisp
    {:compartment %1, :entry true}})

(attribute libcall
  {:spellings ["cheri_libcall" "cheriot_libcall"] :on :function :arguments [] :lisp
    {:compartment "libcalls", :libcall true}})

(attribute callback
  {:spellings ["cheri_ccallback" "cheriot_ccallback"] :on :pointer-type :arguments [] :lisp
    {:callback true}})

(attribute minimum-stack
  {:spellings ["cheriot_minimum_stack" "cheriot::minimum_stack" "cheri::minimum_stack"] :on
    :function :arguments [:integer] :lisp {:min-stack %1}})

(attribute interrupt-state
  {:spellings
    ["cheriot::interrupt_state" "cheri::interrupt_state" "cheri_interrupt_state"
      "cheriot_interrupt_state"]
    :on :function :arguments [:word] :one-of
    {:enabled :enabled, :disabled :disabled, :inherit :inherit} :lisp {:interrupts %1}})

(attribute mmio
  {:spellings ["cheriot_mmio"] :on :variable :arguments [:text :permissions] :lisp
    {:mmio %1, :permissions %2}})

(attribute shared-object
  {:spellings ["cheriot_shared_object"] :on :variable :arguments [:text :permissions] :lisp
    {:shared-object %1, :permissions %2}})

(attribute sealed
  {:spellings ["cheriot_sealed"] :on :variable :arguments [:text :text] :lisp
    {:sealed [%1 %2]}})

(attribute no-subobject-bounds
  {:spellings ["cheri_no_subobject_bounds"] :on :variable :arguments [] :lisp
    {:subobject-bounds false}})

(permission "R" {:name permitLoad,                  :bit 31})
(permission "W" {:name permitStore,                 :bit 30})
(permission "c" {:name permitLoadStoreCapabilities, :bit 29})
(permission "m" {:name permitLoadMutable,           :bit 28})
(permission "g" {:name permitLoadGlobal,            :bit 27})
