;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(builtin __is_abstract {:kind :trait, :lisp :evaluate, :uses 1})
(builtin __is_aggregate {:kind :trait, :lisp :evaluate, :uses 1})
(builtin __is_array {:kind :trait, :lisp :evaluate, :uses 2})
(builtin __is_assignable {:kind :trait, :lisp :evaluate, :uses 2})
(builtin __is_base_of {:kind :trait, :lisp :evaluate, :uses 1})
(builtin __is_convertible
  {:kind :trait, :lisp :evaluate, :uses 0,
    :doc "libc++'s is_convertible (round 16; not in the RTOS closure count)"})
(builtin __is_class {:kind :trait, :lisp :evaluate, :uses 1})
(builtin __is_compound {:kind :trait, :lisp :evaluate, :uses 2})
(builtin __is_const {:kind :trait, :lisp :evaluate, :uses 2})
(builtin __is_constructible {:kind :trait, :lisp :evaluate, :uses 1})
(builtin __is_convertible_to {:kind :trait, :lisp :evaluate, :uses 1})
(builtin __is_destructible {:kind :trait, :lisp :evaluate, :uses 2})
(builtin __is_empty {:kind :trait, :lisp :evaluate, :uses 1})
(builtin __is_enum {:kind :trait, :lisp :evaluate, :uses 2})
(builtin __is_final {:kind :trait, :lisp :evaluate, :uses 2})
(builtin __is_floating_point
  {:kind :trait, :lisp :evaluate, :uses 0, :doc "C++23 std::is_floating_point_v"})
(builtin __is_fundamental {:kind :trait, :lisp :evaluate, :uses 2})
(builtin __is_integral {:kind :trait, :lisp :evaluate, :uses 2})
(builtin __is_literal_type {:kind :trait, :lisp :evaluate, :uses 1})
(builtin __is_lvalue_reference {:kind :trait, :lisp :evaluate, :uses 2})
(builtin __is_member_function_pointer {:kind :trait, :lisp :evaluate, :uses 2})
(builtin __is_member_object_pointer {:kind :trait, :lisp :evaluate, :uses 2})
(builtin __is_member_pointer {:kind :trait, :lisp :evaluate, :uses 2})
(builtin __is_nothrow_assignable {:kind :trait, :lisp :evaluate, :uses 1})
(builtin __is_nothrow_constructible {:kind :trait, :lisp :evaluate, :uses 1})
(builtin __is_nullptr_t {:kind :trait, :lisp :evaluate, :uses 2})
(builtin __is_object {:kind :trait, :lisp :evaluate, :uses 2})
(builtin __is_pod {:kind :trait, :lisp :evaluate, :uses 1})
(builtin __is_pointer {:kind :trait, :lisp :evaluate, :uses 2})
(builtin __is_polymorphic {:kind :trait, :lisp :evaluate, :uses 1})
(builtin __is_reference {:kind :trait, :lisp :evaluate, :uses 2})
(builtin __is_rvalue_reference {:kind :trait, :lisp :evaluate, :uses 2})
(builtin __is_same
  {:kind :trait, :lisp :evaluate, :uses 0,
    :doc "libc++'s is_same (round 16; not in the RTOS closure count)"})
(builtin __is_scalar {:kind :trait, :lisp :evaluate, :uses 2})
(builtin __is_signed {:kind :trait, :lisp :evaluate, :uses 2})
(builtin __is_standard_layout {:kind :trait, :lisp :evaluate, :uses 1})
(builtin __is_trivial {:kind :trait, :lisp :evaluate, :uses 1})
(builtin __is_trivially_assignable {:kind :trait, :lisp :evaluate, :uses 1})
(builtin __is_trivially_constructible {:kind :trait, :lisp :evaluate, :uses 1})
(builtin __is_trivially_destructible {:kind :trait, :lisp :evaluate, :uses 1})
(builtin __is_union {:kind :trait, :lisp :evaluate, :uses 1})
(builtin __is_unsigned {:kind :trait, :lisp :evaluate, :uses 2})
(builtin __is_void {:kind :trait, :lisp :evaluate, :uses 2})
(builtin __is_volatile {:kind :trait, :lisp :evaluate, :uses 2})
(builtin __has_trivial_constructor {:kind :trait, :lisp :evaluate, :uses 1})
(builtin __has_unique_object_representations {:kind :trait, :lisp :evaluate, :uses 1})
(builtin __has_virtual_destructor {:kind :trait, :lisp :evaluate, :uses 1})
(builtin __reference_binds_to_temporary {:kind :trait, :lisp :evaluate, :uses 1})
(builtin __array_extent {:kind :trait, :lisp :evaluate, :uses 2})
(builtin __make_integer_seq
  {:kind :trait, :lisp :evaluate, :uses 2, :doc "a template: integer_sequence<T, 0..N-1>"})
(builtin __builtin_is_constant_evaluated
  {:kind :trait, :lisp :evaluate, :uses 2,
    :doc "true inside the constant evaluator, false in the LISP"})
(builtin __builtin_constant_p
  {:kind :trait, :lisp :evaluate, :uses 2,
    :doc "1 when the evaluator can fold the argument, else 0"})
(builtin __builtin_offsetof {:kind :trait, :lisp (offsetof %1 %2), :uses 1})

(builtin __builtin_cheri_address_get {:kind :capability, :lisp (cap-address %1), :uses 8})
(builtin __builtin_cheri_address_set
  {:kind :capability, :lisp (cap-with-address %1 %2), :uses 6})
(builtin __builtin_cheri_address_increment {:kind :capability, :lisp (cap-add %1 %2), :uses 1})
(builtin __builtin_cheri_offset_increment {:kind :capability, :lisp (cap-add %1 %2), :uses 4})
(builtin __builtin_cheri_base_get {:kind :capability, :lisp (cap-base %1), :uses 6})
(builtin __builtin_cheri_top_get {:kind :capability, :lisp (cap-top %1), :uses 5})
(builtin __builtin_cheri_length_get {:kind :capability, :lisp (cap-length %1), :uses 7})
(builtin __builtin_cheri_bounds_set
  {:kind :capability, :lisp (cap-narrow-round %1 %2), :uses 4})
(builtin __builtin_cheri_bounds_set_exact
  {:kind :capability, :lisp (cap-narrow %1 %2), :uses 5})
(builtin __builtin_cheri_perms_get {:kind :capability, :lisp (cap-perms %1), :uses 4})
(builtin __builtin_cheri_perms_and {:kind :capability, :lisp (cap-and-perms %1 %2), :uses 7})
(builtin __builtin_cheri_tag_get {:kind :capability, :lisp (cap-valid? %1), :uses 27})
(builtin __builtin_cheri_tag_get_temporal
  {:kind :capability, :lisp (cap-valid? %1), :uses 4,
    :doc "CHERIoT: the tag after the load filter (revocation)"})
(builtin __builtin_cheri_tag_clear {:kind :capability, :lisp (cap-clear-tag %1), :uses 2})
(builtin __builtin_cheri_type_get {:kind :capability, :lisp (cap-type %1), :uses 6})
(builtin __builtin_cheri_seal {:kind :capability, :lisp (cap-seal %1 %2), :uses 4})
(builtin __builtin_cheri_unseal {:kind :capability, :lisp (cap-unseal %1 %2), :uses 5})
(builtin __builtin_cheri_seal_entry
  {:kind :capability, :lisp (cap-seal-entry %1), :uses 0,
    :doc
    "not in the closure; clang's builtin (CHERIoT LLVM fd016fee Builtins.td CheriPermsSealEntry), so C writes the shared form (10.2)"})
(builtin __builtin_cheri_cap_build
  {:kind :capability, :lisp (cap-build %1 %2), :uses 0,
    :doc
    "not in the closure; clang's builtin (Builtins.td, __builtin_cheri_cap_build), so C writes the shared form (10.2)"})
(builtin __builtin_cheri_subset_test {:kind :capability, :lisp (cap-subset? %1 %2), :uses 6})
(builtin __builtin_cheri_equal_exact
  {:kind :capability, :lisp (cap-equal-exact %1 %2), :uses 11})
(builtin __builtin_cheri_program_counter_get {:kind :capability, :lisp (cap-pcc), :uses 3})
(builtin __builtin_cheri_stack_get {:kind :capability, :lisp (cap-csp), :uses 5})
(builtin __builtin_cheri_representable_alignment_mask
  {:kind :capability, :lisp (representable-mask %1), :uses 5})
(builtin __builtin_cheri_round_representable_length
  {:kind :capability, :lisp (representable-length %1), :uses 5})
(builtin __builtin_cheri_high_get
  {:kind :capability, :lisp (cap-high-bits %1), :uses 0})
(builtin __builtin_cheri_high_set
  {:kind :capability, :lisp (cap-set-high-bits %1 %2), :uses 0})
(builtin __builtin_cheri_copy_from_high
  {:kind :capability, :lisp (cap-high-bits %1), :uses 0})
(builtin __builtin_cheri_copy_to_high
  {:kind :capability, :lisp (cap-set-high-bits %1 %2), :uses 0})
(builtin __builtin_cheriot_sealing_type
  {:kind :capability, :lisp (sealing-type %1), :uses 1,
    :doc "compartment-macros.h:201-204: the import of __export.sealing_type.C.%1"})
(builtin __builtin_no_change_bounds
  {:kind :capability, :lisp %1, :uses 1, :doc "a marker: no sub-object bounds on the result"})
(builtin __builtin_address_get
  {:kind :capability, :lisp (cap-address %1), :uses 1,
    :doc "checked in phase 3: the spelling CHERIoT LLVM accepts"})
(builtin __builtin_address_set
  {:kind :capability, :lisp (cap-with-address %1 %2), :uses 1,
    :doc "checked in phase 3, as above"})

(builtin __builtin_clzg {:kind :bits, :lisp (clz %1), :uses 4})
(builtin __builtin_clzl {:kind :bits, :lisp (clz %1), :uses 2})
(builtin __builtin_ctz {:kind :bits, :lisp (ctz %1), :uses 3})
(builtin __builtin_ctzg {:kind :bits, :lisp (ctz %1), :uses 3})
(builtin __builtin_ctzl {:kind :bits, :lisp (ctz %1), :uses 1})
(builtin __builtin_ctzll {:kind :bits, :lisp (ctz %1), :uses 1})
(builtin __builtin_ffs {:kind :bits, :lisp (ffs %1), :uses 2})
(builtin __builtin_popcount {:kind :bits, :lisp (popcount %1), :uses 1})
(builtin __builtin_popcountg {:kind :bits, :lisp (popcount %1), :uses 2})
(builtin __builtin_popcountl {:kind :bits, :lisp (popcount %1), :uses 1})
(builtin __builtin_popcountll {:kind :bits, :lisp (popcount %1), :uses 1})
(builtin __builtin_align_up {:kind :bits, :lisp (align-up %1 %2), :uses 2})
(builtin __builtin_align_down {:kind :bits, :lisp (align-down %1 %2), :uses 1})
(builtin __builtin_is_aligned {:kind :bits, :lisp (aligned? %1 %2), :uses 1})
(builtin __builtin_bit_cast {:kind :bits, :lisp (cast.bits %1 %2), :uses 1})

(builtin __builtin_add_overflow {:kind :checked, :lisp (add.checked %1 %2 %3), :uses 3})
(builtin __builtin_mul_overflow {:kind :checked, :lisp (mul.checked %1 %2 %3), :uses 2})

(builtin __builtin_memcmp {:kind :memory, :lisp (memcmp %1 %2 %3), :uses 2})
(builtin __builtin_strcmp {:kind :memory, :lisp (strcmp %1 %2), :uses 4})
(builtin __builtin_strlen {:kind :memory, :lisp (strlen %1), :uses 1})
(builtin __builtin_char_memchr {:kind :memory, :lisp (memchr %1 %2 %3), :uses 1})
(builtin __builtin_wcslen {:kind :memory, :lisp (wcslen %1), :uses 1})
(builtin __builtin_wmemchr {:kind :memory, :lisp (wmemchr %1 %2 %3), :uses 1})
(builtin __builtin_wmemcmp {:kind :memory, :lisp (wmemcmp %1 %2 %3), :uses 1})
(builtin __builtin_addressof {:kind :memory, :lisp (addr-of %1), :uses 1})
(builtin __builtin_launder {:kind :memory, :lisp %1, :uses 1})

(builtin __builtin_huge_val {:kind :float, :lisp (the f64 :infinity), :uses 1})
(builtin __builtin_huge_valf {:kind :float, :lisp (the f32 :infinity), :uses 1})
(builtin __builtin_huge_vall
  {:kind :float, :lisp (the f64 :infinity), :uses 1, :doc "long double is double on CHERIoT"})
(builtin __builtin_nan {:kind :float, :lisp (the f64 :nan), :uses 1})
(builtin __builtin_nanf {:kind :float, :lisp (the f32 :nan), :uses 1})
(builtin __builtin_nanl {:kind :float, :lisp (the f64 :nan), :uses 1})
(builtin __builtin_nans {:kind :float, :lisp (the f64 :signalling-nan), :uses 1})
(builtin __builtin_nansf {:kind :float, :lisp (the f32 :signalling-nan), :uses 1})
(builtin __builtin_nansl {:kind :float, :lisp (the f64 :signalling-nan), :uses 1})
(builtin __builtin_isinf {:kind :float, :lisp (infinite? %1), :uses 2})
(builtin __builtin_isnan {:kind :float, :lisp (nan? %1), :uses 2})

(builtin __builtin_FILE {:kind :source, :lisp :evaluate, :uses 2})
(builtin __builtin_FUNCTION {:kind :source, :lisp :evaluate, :uses 3})
(builtin __builtin_LINE {:kind :source, :lisp :evaluate, :uses 2})
(builtin __builtin_COLUMN {:kind :source, :lisp :evaluate, :uses 2})

(builtin __builtin_assume {:kind :misc, :lisp (assume %1), :uses 4})
(builtin __builtin_expect {:kind :misc, :lisp %1, :uses 2})
(builtin __builtin_trap {:kind :misc, :lisp (trap), :uses 10})
(builtin __builtin_return_address {:kind :misc, :lisp (return-address %1), :uses 6})
(builtin __builtin_va_start {:kind :misc, :lisp (va-start %1), :uses 1})
