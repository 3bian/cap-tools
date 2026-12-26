// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cc;

fn ok(source: &str) -> String {
    let r = cc(&["--language", "c++"], source);
    assert_eq!(r.status, 0, "failed for:\n{source}\nstderr:\n{}", r.stderr);
    r.stdout
}

#[test]
fn friend_mutable_and_no_unique_address() {
    let out = ok(r#"
struct Empty {};
class Box {
    friend class Helper;
    friend int peek(Box b) { return b.v; }
    [[no_unique_address]] Empty tag;
    mutable int hits;
public:
    int v;
    int read() const { return hits; }
};
"#);
    assert!(out.contains(":friends [Helper peek]"), "{out}");
    assert!(out.contains(":no-unique-address true"), "{out}");
    assert!(out.contains(":mutable true"), "{out}");
}

#[test]
fn thread_local_and_extern_cpp_blocks() {
    let out = ok(r#"
thread_local int tls_counter = 0;
extern "C" {
    int c_api(int x);
    extern "C++" {
        int cpp_nested(int x) { return x + 1; }
    }
}
int use_tls() {
    thread_local int local_tls = 3;
    return tls_counter + local_tls + cpp_nested(1);
}
"#);
    assert!(out.contains(":thread-local true"), "{out}");
    assert!(out.contains("cxx/_Z10cpp_nestedi"), "{out}");
}

#[test]
fn block_using_alias_and_member_using() {
    let out = ok(r#"
enum class Color { Red, Green };
struct Base {
    using Value = int;
    int get() { return 7; }
};
struct Derived : Base {
    using Base::get;
    using typename Base::Value;
    using enum Color;
    Value x;
};
int f() {
    using I = int;
    I a = 4;
    return a;
}
"#);
    assert!(out.contains("(deftype I int)"), "{out}");
    assert!(out.contains("(record Derived"), "{out}");
}

#[test]
fn unnamed_and_local_classes() {
    let out = ok(r#"
struct { int a; } anon_var;
int compute(int x) {
    struct Local {
        int v;
        int inc() { return v + 1; }
    };
    Local l;
    l.v = x;
    return l.inc();
}
"#);
    assert!(out.contains("__cap_anon_"), "{out}");
    assert!(out.contains("(record Local"), "{out}");
}

#[test]
fn deducing_this_spaceship_and_multidim_subscript() {
    let out = ok(r#"
struct Grid {
    int data[4];
    int at(this Grid& self, int i) { return self.data[i]; }
    int operator[](int r, int c) { return data[r * 2 + c]; }
    int operator<=>(const Grid& other) const = default;
};
int use_ops(int a, int b, Grid g) {
    int cmp = (a <=> b);
    return cmp + g[1, 1];
}
"#);
    assert!(out.contains(":cpp/deducing-this true"), "{out}");
    assert!(out.contains("(spaceship a b)"), "{out}");
    assert!(out.contains("(call cxx/_ZN4GridixEii"), "{out}");
}

#[test]
fn cpp20_modules_and_partitions() {
    let out = ok(r#"
module;
export module math.core:impl;
import std.base;
export import math.types;
export int add(int a, int b) { return a + b; }
export {
    int sub(int a, int b) { return a - b; }
}
module :private;
int secret() { return 42; }
"#);
    assert!(
        out.contains("(namespace math.core {:export-module true, :partition \"impl\"})"),
        "{out}"
    );
    assert!(out.contains("(import std.base [])"), "{out}");
    assert!(out.contains("(reexport math.types [])"), "{out}");
    assert!(out.contains(":export true"), "{out}");
    assert!(
        out.contains("(namespace math.core {:private-fragment true})"),
        "{out}"
    );
}

#[test]
fn forward_declared_template_class_keeps_valid_top_level_forms() {
    let out = ok(r#"
template <class T> struct Trait;
template <class T> struct Trait {
    static constexpr const bool value = true;
};
int f() { return Trait<int>::value ? 1 : 0; }
"#);
    assert!(out.contains("(ns stdin {:language :c++})"), "{out}");
    let mut depth = 0i32;
    for ch in out.chars() {
        if ch == '(' {
            depth += 1;
        } else if ch == ')' {
            depth -= 1;
            assert!(depth >= 0, "unbalanced closing paren in:\n{out}");
        }
    }
    assert_eq!(depth, 0, "unbalanced parens in:\n{out}");
}
