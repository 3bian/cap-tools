// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cc;

fn ok(source: &str) -> String {
    let r = cc(&["--language", "c++"], source);
    assert_eq!(r.status, 0, "failed for:\n{source}\nstderr:\n{}", r.stderr);
    r.stdout
}

#[test]
fn multiple_and_virtual_inheritance_vtables_and_thunks() {
    let out = ok(r#"
struct BaseA {
    int a;
    virtual int fa() { return a; }
};
struct BaseB {
    int b;
    virtual int fb() { return b; }
};
struct Diamond : public virtual BaseA, public BaseB {
    int d;
    int fb() override { return b + d; }
};
"#);
    assert!(out.contains(":bases [BaseA BaseB]"), "{out}");
    assert!(out.contains(":virtual-bases [BaseA]"), "{out}");
    assert!(out.contains("(vtable vtable.Diamond.BaseB"), "{out}");
    assert!(out.contains("_ZThn"), "{out}");
    assert!(out.contains("(rtti-info cxx/_ZTI"), "{out}");
}

#[test]
fn virtual_function_overloads_distinct_slots() {
    let out = ok(r#"
struct Poly {
    virtual int f(int x) { return x; }
    virtual int f(double x) { return 2; }
};
struct Sub : Poly {
    int f(int x) override { return x + 1; }
    int f(double x) override { return 3; }
};
"#);
    assert!(out.contains("(record vtable.Poly"), "{out}");
    assert!(out.contains("(record vtable.Sub"), "{out}");
}

#[test]
fn pointers_to_data_and_function_members() {
    let out = ok(r#"
struct Pair {
    int x;
    int add(int y) { return x + y; }
};
int test_pm(Pair p, Pair* pp) {
    int Pair::*px = &Pair::x;
    int (Pair::*pf)(int) = &Pair::add;
    int a = p.*px;
    int b = pp->*px;
    int c = p.*pf(5);
    return a + b + c;
}
"#);
    assert!(out.contains("(member-ptr Pair int)"), "{out}");
    assert!(out.contains("(member-fn-ptr Pair [int] int)"), "{out}");
    assert!(out.contains("(member-access p px)"), "{out}");
    assert!(out.contains("(member-call p pf"), "{out}");
}

#[test]
fn rtti_typeid_and_dynamic_cast() {
    let out = ok(r#"
struct Base { virtual int id() { return 1; } };
struct Derived : Base { int id() override { return 2; } };
Derived* downcast(Base* b) {
    (void)typeid(*b);
    return dynamic_cast<Derived*>(b);
}
"#);
    assert!(out.contains("(rtti-info cxx/_ZTI"), "{out}");
    assert!(out.contains("(typeid (deref b))"), "{out}");
    assert!(out.contains("(cast.dynamic (ptr Derived) b)"), "{out}");
}

#[test]
fn rvalue_refs_forwarding_and_smart_pointers() {
    let out = ok(r#"
int take_rref(int&& x) { return x; }
template <class T>
T&& fwd(T& x) { return std::forward<T>(x); }
int use_ptrs(std::shared_ptr<int> sp, std::weak_ptr<int> wp) {
    (void)sp;
    (void)wp;
    int v = 5;
    return take_rref(fwd<int>(v));
}
"#);
    assert!(out.contains("(rref int)"), "{out}");
    assert!(out.contains("(forward T (deref x))"), "{out}");
    assert!(out.contains("(shared int)"), "{out}");
    assert!(out.contains("(weak int)"), "{out}");
}

#[test]
fn conversion_operators_and_conditional_aggregate_temporaries() {
    let out = ok(r#"
struct Agg { int a; int b; };
struct Holder {
    int v;
    Holder(int n) : v(n) {}
    ~Holder() {}
    operator int&() { return v; }
};
int test_temps(bool cond) {
    Agg x = cond ? Agg{1, 2} : Agg{};
    int y = cond ? Holder(3).v : Holder(4).v;
    int z(9);
    return x.a + y + z;
}
"#);
    assert!(out.contains("(make Agg"), "{out}");
    assert!(out.contains("(zero-init Agg)"), "{out}");
}
