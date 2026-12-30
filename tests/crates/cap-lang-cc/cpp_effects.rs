// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cc;

fn ok(source: &str) -> String {
    let r = cc(&["--language", "c++"], source);
    assert_eq!(r.status, 0, "failed for:\n{source}\nstderr:\n{}", r.stderr);
    r.stdout
}

#[test]
fn full_cpp23_lambdas() {
    let out = ok(r#"
struct Owner {
    int v;
    Owner(int n) : v(n) {}
    ~Owner() {}
    int run() {
        int base = 10;
        auto f = [x(base + 1), y{2}, *this](int z) mutable noexcept -> int {
            x = x + y;
            return x + v + z;
        };
        auto g = []<typename T>(T a) static constexpr -> T {
            return a;
        };
        return f(3) + g(4);
    }
};
"#);
    assert!(out.contains("{:cpp/lambda true}"), "{out}");
}

#[test]
fn exceptions_try_catch_throw_rethrow_and_noexcept() {
    let out = ok(r#"
int safe_fn(int x) noexcept { return x; }
int risky(int x) {
    if (x < 0) {
        throw x;
    }
    return x;
}
int handle(int x) {
    bool ne = noexcept(safe_fn(x));
    try {
        return risky(x);
    } catch (int e) {
        if (e == -1) {
            throw;
        }
        return ne ? e : 0;
    } catch (...) {
        return -99;
    }
}
"#);
    assert!(out.contains("(try "), "{out}");
    assert!(out.contains("(catch [e int]"), "{out}");
    assert!(out.contains("(catch-all "), "{out}");
    assert!(out.contains("(throw x)"), "{out}");
    assert!(out.contains("(rethrow)"), "{out}");
    assert!(out.contains("(noexcept-expr "), "{out}");
    assert!(out.contains(":noexcept true"), "{out}");
}

#[test]
fn coroutines_co_await_co_yield_co_return_and_handle() {
    let out = ok(r#"
struct Task { int dummy; };
Task generator(int n, std::coroutine_handle<> h) {
    int v = co_await n;
    co_yield v + 1;
    if (!h.done()) {
        h.resume();
    }
    h.destroy();
    co_return v;
}
"#);
    assert!(out.contains("(co-await n)"), "{out}");
    assert!(out.contains("(co-yield "), "{out}");
    assert!(out.contains("(co-return v)"), "{out}");
    assert!(out.contains("(coro-done? h)"), "{out}");
    assert!(out.contains("(coro-resume h)"), "{out}");
    assert!(out.contains("(coro-destroy h)"), "{out}");
}

#[test]
fn purecap_rv64y_predefined_macros_and_align_builtins() {
    let r_cpp = cc(
        &[
            "--language",
            "c++",
            "--target",
            "riscv64y-linux-gnu",
            "-dM",
            "-E",
        ],
        "",
    );
    assert_eq!(r_cpp.status, 0, "{}", r_cpp.stderr);
    for needle in [
        "#define __CHERI_PURE_CAPABILITY__ 2",
        "#define __SIZEOF_POINTER__ 16",
        "#define __INTPTR_TYPE__ __intcap",
        "#define __UINTPTR_TYPE__ unsigned __intcap",
        "#define __INTPTR_WIDTH__ 128",
        "#define __UINTPTR_WIDTH__ 128",
        "#define __STDCPP_DEFAULT_NEW_ALIGNMENT__ 16",
    ] {
        assert!(
            r_cpp.stdout.contains(needle),
            "missing `{needle}` in C++ -dM output"
        );
    }

    let r_c = cc(&["--target", "riscv64y-linux-gnu", "-dM", "-E"], "");
    assert_eq!(r_c.status, 0, "{}", r_c.stderr);
    for needle in [
        "#define __CHERI_PURE_CAPABILITY__ 2",
        "#define __UINTPTR_TYPE__ unsigned __intcap",
        "#define __INTPTR_WIDTH__ 128",
        "#define __UINTPTR_WIDTH__ 128",
    ] {
        assert!(
            r_c.stdout.contains(needle),
            "missing `{needle}` in C -dM output"
        );
    }

    let align = cc(
        &["import", "--target", "riscv64y-linux-gnu"],
        "#if !__has_builtin(__builtin_align_up) || !__has_builtin(__builtin_align_down) || !__has_builtin(__builtin_is_aligned)\n#error \"missing align builtins\"\n#endif\nvoid *align_ptr(void *p) {\n    void *u = __builtin_align_up(p, 16);\n    return __builtin_align_down(u, 16);\n}\n",
    );
    assert_eq!(align.status, 0, "{}", align.stderr);
}

#[test]
fn purecap_rv64y_capability_atomics_and_c_constraint_asm() {
    let atomics = cc(
        &["import", "--target", "riscv64y-linux-gnu"],
        r#"
void *cap_atomic_ops(_Atomic(void *) *slot, void *exp, void *des) {
    void *cur = __atomic_load_n(slot, __ATOMIC_ACQUIRE);
    __atomic_store_n(slot, des, __ATOMIC_RELEASE);
    __atomic_compare_exchange_n(slot, &exp, des, 0, __ATOMIC_SEQ_CST, __ATOMIC_ACQUIRE);
    return __atomic_exchange_n(slot, cur, __ATOMIC_ACQ_REL);
}
"#,
    );
    assert_eq!(atomics.status, 0, "{}", atomics.stderr);
    assert!(
        atomics.stdout.contains("(compare-and-set-vals! "),
        "{}",
        atomics.stdout
    );
    assert!(
        atomics.stdout.contains("(reset-vals! "),
        "{}",
        atomics.stdout
    );

    let asm = cc(
        &["import", "--target", "riscv64y-linux-gnu"],
        r#"
void *cap_asm_wrapper(void *buf) {
    void *out;
    __asm__ volatile ("ymv %0, %1" : "=C"(out) : "C"(buf));
    __asm__ volatile ("yaddi %0, %0, 8" : "+C"(out));
    return out;
}
"#,
    );
    assert_eq!(asm.status, 0, "{}", asm.stderr);
    assert!(asm.stdout.contains("\"=C\""), "{}", asm.stdout);
    assert!(asm.stdout.contains("\"+C\""), "{}", asm.stdout);
}

#[test]
fn no_exceptions_and_no_rtti_enforce_x005() {
    let no_eh = cc(
        &["--language", "c++", "-fno-exceptions"],
        "int f(int x) { try { throw x; } catch (...) { return 0; } }\n",
    );
    assert_ne!(no_eh.status, 0);
    assert!(no_eh.stderr.contains("error[X005]"), "{}", no_eh.stderr);

    let no_rtti = cc(
        &["--language", "c++", "-fno-rtti"],
        "struct B { virtual int f() { return 1; } };\nstruct D : B {};\nD *g(B *b) { return dynamic_cast<D *>(b); }\n",
    );
    assert_ne!(no_rtti.status, 0);
    assert!(no_rtti.stderr.contains("error[X005]"), "{}", no_rtti.stderr);
}

#[test]
fn builtin_uint128_t_and_kr_c_parameter_lists_parse_and_import() {
    let u128_src = r#"
typedef unsigned long u64;
u64 mul_hi(u64 lhs, u64 rhs) {
    __uint128_t const product = (__uint128_t)lhs * (__uint128_t)rhs;
    __int128_t const signed_prod = (__int128_t)product;
    return (u64)(product >> 64) + (u64)signed_prod;
}
"#;
    let r = cc(&["import", "--target", "riscv64y-linux-gnu"], u128_src);
    assert_eq!(r.status, 0, "{}", r.stderr);

    let kr_src = r#"
struct node { int kind; };
static int calcsize(n)
    struct node *n;
{
    return n->kind;
}
int add_pair(a, b)
    int a, b;
{
    return a + b;
}
int implicit_int(x)
{
    return x + 1;
}
"#;
    let kr = cc(&["import", "--target", "riscv64y-linux-gnu"], kr_src);
    assert_eq!(kr.status, 0, "{}", kr.stderr);
    assert!(kr.stdout.contains("calcsize"), "{}", kr.stdout);
    assert!(kr.stdout.contains("add_pair"), "{}", kr.stdout);
    assert!(kr.stdout.contains("implicit_int"), "{}", kr.stdout);
}
