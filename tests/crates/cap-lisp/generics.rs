// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_lisp::desugar::generics::{
    CONSTRAINT_AND, CONSTRAINT_OR, Monomorphizer, NO_CONSTRAINT, PARAM_CONST, PARAM_TYPE,
};
use cap_lisp::desugar::traits::TraitTable;

#[test]
fn concept_subsumption_orders_more_constrained_template() {
    let mut mono = Monomorphizer::new();
    let a = mono.concepts.atomic(b"(is-integral T)");
    let b = mono.concepts.atomic(b"(is-signed T)");
    let ab = mono.concepts.combine(CONSTRAINT_AND, a, b);
    let a_or_b = mono.concepts.combine(CONSTRAINT_OR, a, b);

    assert!(mono.concepts.subsumes(ab, a));
    assert!(mono.concepts.subsumes(ab, b));
    assert!(!mono.concepts.subsumes(a, ab));
    assert!(mono.concepts.subsumes(a, a_or_b));
    assert!(!mono.concepts.subsumes(a_or_b, a));

    let t1 = mono
        .register_template(b"abs_v", &[PARAM_TYPE], &[b"T"], b"(defn ...)", a, 1)
        .unwrap();
    let t2 = mono
        .register_template(b"abs_v", &[PARAM_TYPE], &[b"T"], b"(defn ...)", ab, 2)
        .unwrap();
    let t0 = mono
        .register_template(
            b"abs_v",
            &[PARAM_TYPE, PARAM_CONST],
            &[b"T", b"N"],
            b"(defn ...)",
            NO_CONSTRAINT,
            0,
        )
        .unwrap();
    assert_ne!(t0, t1);
    assert_eq!(mono.select_most_constrained(b"abs_v"), Some(t2));
    assert_eq!(
        mono.record_instance(b"_Z5abs_vIiET_S0_", t2, 10),
        Some(true)
    );
    assert_eq!(
        mono.record_instance(b"_Z5abs_vIiET_S0_", t2, 11),
        Some(false)
    );
    mono.finish();
}

#[test]
fn trait_object_safety_vtable_and_rtti_registration() {
    let mut table = TraitTable::new();
    let safe = table
        .register_trait(b"Display", false, &[b"fmt"], &[b"fn"], &[true], &[false])
        .unwrap();
    let unsafe_obj = table
        .register_trait(
            b"GenericTrait",
            false,
            &[b"convert"],
            &[b"fn"],
            &[true],
            &[true],
        )
        .unwrap();
    assert!(table.is_object_safe(safe));
    assert!(!table.is_object_safe(unsafe_obj));
    table
        .register_vtable(b"_ZTV3Foo", b"Foo", b"Display", 0, 2)
        .unwrap();
    table.register_rtti(b"_ZTI3Foo", b"Foo", 1, 0).unwrap();
    assert_eq!(table.vtable_count(), 1);
    assert_eq!(table.rtti_count(), 1);
    table.finish();
}
