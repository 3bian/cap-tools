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
