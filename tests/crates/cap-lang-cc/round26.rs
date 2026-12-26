// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cc;

fn import(args: &[&str], source: &str) -> String {
    let mut a = vec!["--language", "c++"];
    a.extend_from_slice(args);
    a.push("import");
    let r = cc(&a, source);
    assert!(r.stdout.starts_with("(ns "), "{source}\n{}", r.stderr);
    r.stdout
}

fn exported(args: &[&str], lisp: &str) -> String {
    let mut a: Vec<&str> = args.to_vec();
    a.push("export");
    let r = cc(&a, lisp);
    assert_eq!(r.status, 0, "{lisp}\n{}", r.stderr);
    r.stdout
}

fn round_trips(args: &[&str], source: &str) -> String {
    let first = import(args, source);
    let out = exported(args, &first);
    let second = import(args, &out);
    assert_eq!(
        crate::export::normal(&second),
        crate::export::normal(&first),
        "{out}"
    );
    out
}

fn has(text: &str, want: &str) {
    assert!(text.contains(want), "missing {want:?} in\n{text}");
}

const CHERIOT: [&str; 3] = ["--target", "rv32emc_xcheriot", "-fshort-wchar"];

#[test]
fn the_predefines_are_the_oracles() {
    let r = cc(
        &[
            "--language",
            "c++",
            "--target",
            "rv32emc_xcheriot",
            "-E",
            "-dM",
        ],
        "",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    has(&r.stdout, "#define __CHERIOT__ 20260806");
    has(&r.stdout, "#define __INTPTR_TYPE__ __intcap");
}

#[test]
fn has_feature_answers_as_clang_does() {
    let source = "#if __has_feature(capabilities) && __has_builtin(__builtin_cheri_address_get) \
                  && !__has_feature(cxx_exceptions)\nint yes;\n#endif\n";
    has(&import(&CHERIOT, source), "yes");
}

#[test]
fn intcap_mangles_as_the_oracle_does() {
    let source = "__intcap_t f(__intcap_t a, int i) { return a + i; }";
    has(&import(&CHERIOT, source), "cxx/_Z1fu10__intcap_ti");
}

#[test]
fn an_anonymous_enum_in_a_class_round_trips() {
    let source = "struct A { enum { value = 3, other }; int get() { return value + 1; } };\n\
                  int f() { A a; return A::value + A::other + a.get(); }";
    has(&import(&[], source), "(def ^:const A.value i32 3)");
    let out = round_trips(&[], source);
    has(&out, "enum { value = 3 };");
}

#[test]
fn a_named_enum_in_a_class_round_trips() {
    let source = "struct A { enum K { x = 3, y }; K k; };\n\
                  int f() { A a; a.k = A::y; return a.k + A::x; }";
    round_trips(&[], source);
}

#[test]
fn a_class_templates_enum_and_its_specialisations_round_trip() {
    let source = "template <class T> struct I { enum { value = 0 }; };\n\
                  template <> struct I<wchar_t> { enum { value = 1 }; };\n\
                  template <> struct I<char16_t> { enum { value = 2 }; };\n\
                  template <> struct I<unsigned short> { enum { value = 3 }; };\n\
                  int f() { return I<wchar_t>::value + I<char16_t>::value; }";
    let out = round_trips(&[], source);
    has(
        &out,
        "template <>\nstruct I<wchar_t> {\nenum { value = 1 };\n};",
    );
}

#[test]
fn character_types_overload_and_mangle_apart() {
    let source = "int g(wchar_t c) { return c; }\n\
                  int g(char32_t c) { return c + 1; }\n\
                  int h(char c) { return c; }\n\
                  int h(int c) { return c + 1; }\n\
                  int f() { return g(L'a') + g(U'b') + h('c'); }";
    let lisp = import(&[], source);
    has(&lisp, "cxx/_Z1gw");
    has(&lisp, "cxx/_Z1gDi");
    has(&lisp, "(cxx/_Z1hc (the char 99))");
    round_trips(&[], source);
}

#[test]
fn explicit_template_parameter_lambda_deduces_and_calls() {
    let source = "auto bench = []<typename F>(F f) { return f(7); };\n\
                  int run() { return bench([](int x) { return x + 1; }); }";
    let lisp = import(&CHERIOT, source);
    has(&lisp, "cxx/_ZNK14__cap_lambda_1clI14__cap_lambda_2EEDaT_");
    has(&lisp, "cxx/_ZNK14__cap_lambda_2clEi");
}

#[test]
fn static_constexpr_string_pointer_member_parses() {
    let source = "struct Source { static constexpr const char *Name = \"Stub\"; };\n\
                  const char *get_name() { return Source::Name; }";
    let lisp = import(&CHERIOT, source);
    has(&lisp, "Source");
    has(&lisp, "cxx/_Z8get_namev");
}

#[test]
fn default_constructed_templated_constructor_instantiates() {
    let source = "template<typename T, typename D> struct Box {\n\
                    T *p;\n\
                    template<bool Dummy = true> Box() : p(0) {}\n\
                  };\n\
                  struct Del {};\n\
                  int f() { Box<int, Del> b; return b.p == 0; }";
    let lisp = import(&CHERIOT, source);
    has(&lisp, "Box");
    has(&lisp, "cxx/_Z1fv");
}

#[test]
fn function_template_specialisation_as_nttp_calls_target() {
    let source = "template<typename T> int tok(int x) { return x + (int)sizeof(T); }\n\
                  template<auto Fn> int call(int x) { return Fn(x); }\n\
                  int f() { return call<tok<int>>(1); }";
    let lisp = import(&CHERIOT, source);
    has(&lisp, "cxx/_Z3tokIiEii");
    has(&lisp, "cxx/_Z1fv");
}

#[test]
fn class_template_instantiation_preserves_full_expression_scope() {
    let source = "template<typename T> struct Cap {\n\
                    static constexpr int tag = 1;\n\
                    T *p;\n\
                    struct Proxy { Cap &c; Proxy(Cap &x) : c(x) {} operator int() const { return 5; } };\n\
                    Cap(T *x) : p(x) {}\n\
                    Proxy bounds() { return Proxy{*this}; }\n\
                  };\n\
                  template<typename T> Cap(T *) -> Cap<T>;\n\
                  struct View { const char *p; int n; View(const char *a, int b) : p(a), n(b) {} };\n\
                  int write_msg(const char *msg) {\n\
                    View v{msg, static_cast<int>(Cap{msg}.bounds())};\n\
                    return v.n;\n\
                  }";
    let lisp = import(&CHERIOT, source);
    has(&lisp, "cxx/_Z9write_msgPKc");
}

#[test]
fn header_static_inline_init_section_function_is_pruned_when_uncalled() {
    let source = "# 1 \"main.c\"\n\
                  # 1 \"hdr.h\" 1\n\
                  extern int missing_init_helper(void);\n\
                  static inline int __attribute__((section(\".init.text\"))) unused_init_inline(void) {\n\
                    return missing_init_helper();\n\
                  }\n\
                  static inline int __attribute__((used, section(\".init.text\"))) kept_used_inline(void) {\n\
                    return 7;\n\
                  }\n\
                  static int __attribute__((section(\".initcall6.init\"))) kept_section_var = 3;\n\
                  # 2 \"main.c\" 2\n\
                  int entry(void) { return 42; }\n";
    let r = cc(&["--target", "rv64imac", "import"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        !r.stdout.contains("\n(defn unused_init_inline ")
            && !r.stdout.contains("missing_init_helper"),
        "uncalled header static inline __init function should be pruned:\n{}",
        r.stdout
    );
    has(&r.stdout, "kept_used_inline");
    has(&r.stdout, "kept_section_var");
    has(&r.stdout, "entry");
}

#[test]
fn long_mangled_nttp_and_pointer_structured_binding_deduce() {
    let source = "template<typename A, typename B> struct Pair { A first; B second; };\n\
                  struct LongCapabilityAllocatorState;\n\
                  struct LongSealingTokenKeyState;\n\
                  typedef LongCapabilityAllocatorState *AllocCap;\n\
                  typedef LongSealingTokenKeyState *TokKey;\n\
                  TokKey make_key();\n\
                  template<typename T> struct SealedBox {\n\
                    T *p;\n\
                    SealedBox(T *x) : p(x) {}\n\
                    T *get() { return p; }\n\
                    bool valid() { return p != 0; }\n\
                  };\n\
                  template<typename T>\n\
                  Pair<T *, SealedBox<T>> allocate_long_sealed_pair(int t, AllocCap c, TokKey k) {\n\
                    (void)t; (void)c; (void)k;\n\
                    return {0, SealedBox<T>{0}};\n\
                  }\n\
                  template<auto Fn, typename... Args>\n\
                  auto call_blocking(Args... args) {\n\
                    return Fn(1, args...);\n\
                  }\n\
                  struct Identifier { int value; };\n\
                  static auto cached_key() { static auto k = make_key(); return k; }\n\
                  template<bool E> struct Logger {\n\
                    template<int L = 0> static void log(const char *fmt, auto... args) { (void)fmt; }\n\
                  };\n\
                  int create_id(AllocCap cap, int v) {\n\
                    auto [unsealed, sealed] = call_blocking<allocate_long_sealed_pair<Identifier>>(cap, cached_key());\n\
                    if (!sealed.valid()) return 0;\n\
                    Logger<true>::log(\"id\", sealed.get(), unsealed);\n\
                    unsealed->value = v;\n\
                    return unsealed->value;\n\
                  }";
    let lisp = import(&CHERIOT, source);
    has(&lisp, "cxx/_Z9create_idP28LongCapabilityAllocatorStatei");
    has(
        &lisp,
        "cxx/_ZN6LoggerILb1EE3logILi0EJP10IdentifierS3_EEEvPKcDpT0_",
    );
    has(
        &lisp,
        "args__0 (ptr Identifier) {:unread true}, args__1 (ptr Identifier) {:unread true}",
    );
}

#[test]
fn is_trivially_assignable_handles_references_and_classes() {
    let source = "struct Trivial { int x; };\n\
                  struct NonTrivial { int x; ~NonTrivial() { x = 0; } };\n\
                  static_assert(__is_trivially_assignable(int&, int));\n\
                  static_assert(__is_trivially_assignable(int&, const int&));\n\
                  static_assert(!__is_trivially_assignable(const int&, int));\n\
                  static_assert(!__is_trivially_assignable(int, int));\n\
                  static_assert(__is_trivially_assignable(Trivial&, const Trivial&));\n\
                  static_assert(!__is_trivially_assignable(NonTrivial&, const NonTrivial&));\n\
                  int ok() { return 1; }";
    let r = cc(&["--language", "c++", "import"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    has(&r.stdout, "cxx/_Z2okv");
}

#[test]
fn variadic_template_by_value_destructor_params_lower_to_leases() {
    let source = "struct Owned {\n\
                    int x;\n\
                    Owned() : x(0) {}\n\
                    ~Owned() { x = 0; }\n\
                  };\n\
                  void sink(const Owned &o) { (void)o; }\n\
                  template<typename T, typename... Rest>\n\
                  void forward_pack(T first, Rest... rest) { sink(first); }\n\
                  template<bool E> struct Log {\n\
                    template<int L = 0> static void log(const char *fmt, auto... args) {\n\
                      (void)fmt;\n\
                      forward_pack(args...);\n\
                    }\n\
                  };\n\
                  void run() {\n\
                    Owned o;\n\
                    Log<true>::log(\"msg\", o);\n\
                  }";
    let lisp = import(&CHERIOT, source);
    has(&lisp, "args__0 (lease write Owned)");
    has(&lisp, "first (lease write Owned)");
    has(&lisp, "__cap_copy.");
}
