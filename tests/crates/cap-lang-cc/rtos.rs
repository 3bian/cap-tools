// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{Run, cc};
use std::path::{Path, PathBuf};

fn headers(test: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("rtos-{test}"));
    std::fs::create_dir_all(&dir).unwrap();
    for (name, text) in files {
        std::fs::write(dir.join(name), text).unwrap();
    }
    dir
}

fn import_with(dir: &Path, source: &str) -> Run {
    cc(&["-I", dir.to_str().unwrap(), "import"], source)
}

#[test]
fn header_statics_nothing_reaches_are_not_written() {
    let dir = headers(
        "reach",
        &[(
            "h.h",
            "static inline int leaf(int x) { return x * 2; }\n\
             static inline int mid(int x) { return leaf(x) + 1; }\n\
             static inline int unused(int *p) { return p[9]; }\n\
             static inline int chain(int *p) { return unused(p); }\n\
             static inline int byptr(int x) { return x; }\n",
        )],
    );
    let r = import_with(
        &dir,
        "#include \"h.h\"\nint (*fp)(int) = byptr;\nint f(int x) { return mid(x); }\n",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout
            .contains(";; not reached, not written: (defn unused ..)"),
        "{}",
        r.stdout
    );
    assert!(
        r.stdout
            .contains(";; not reached, not written: (defn chain ..)"),
        "{}",
        r.stdout
    );
    assert!(
        r.stdout.contains("(defn leaf {:private true}"),
        "{}",
        r.stdout
    );
    assert!(
        r.stdout.contains("(defn mid {:private true}"),
        "{}",
        r.stdout
    );
    assert!(
        r.stdout.contains("(defn byptr {:private true}"),
        "{}",
        r.stdout
    );
    let r = import_with(
        &dir,
        "#include \"h.h\"\nint f(int *p) { return chain(p); }\n",
    );
    assert!(r.stderr.contains("warning[W036]"), "{}", r.stderr);
}

#[test]
fn a_headers_function_takes_its_bounds_from_defined_lisp() {
    let good = "typedef unsigned rep_t;\nstatic inline void wideMultiply(rep_t a, rep_t b, rep_t *hi, rep_t *lo) { unsigned long long p = (unsigned long long)a * b; *hi = (rep_t)(p >> 32); *lo = (rep_t)p; }\n";
    let bad = "typedef unsigned rep_t;\nstatic inline void wideMultiply(rep_t a, rep_t b, rep_t *hi, rep_t *lo) { hi[1] = a; *lo = b; }\n";
    let dir = headers("defined", &[("good.h", good), ("bad.h", bad)]);
    let call = "unsigned f(unsigned a) { rep_t h, l; wideMultiply(a, a, &h, &l); return h ^ l; }\n";
    let r = import_with(&dir, &format!("#include \"good.h\"\n{call}"));
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout
            .contains("hi (lease write rep_t) {:initializes true, :counted-by 1}"),
        "{}",
        r.stdout
    );
    let r = import_with(&dir, &format!("#include \"bad.h\"\n{call}"));
    assert!(r.stderr.contains("error[X002]"), "{}", r.stderr);
    let r = import_with(
        &dir,
        "#include \"good.h\"\nunsigned f(unsigned a, rep_t *p) { rep_t l; wideMultiply(a, a, p, &l); return l; }\n",
    );
    assert!(r.stderr.contains("warning[W036]"), "{}", r.stderr);
    let r = cc(&["import"], &bad.replace("hi[1] = a;", "*hi = a;"));
    assert!(!r.stdout.contains(":counted-by 1"), "{}", r.stdout);
}

#[test]
fn a_headers_uncovered_global_is_left_out() {
    let dir = headers(
        "global",
        &[(
            "g.h",
            "struct S;\nextern struct S buf;\nextern char arr[];\nstruct S bad;\nextern int ok;\n",
        )],
    );
    let r = import_with(
        &dir,
        "#include \"g.h\"\nint f(void) { return ok; }\nvoid *gb(void) { return &buf; }\nchar *ga(void) { return arr; }\n",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains(";; left out, not covered: (def bad ..)"),
        "{}",
        r.stdout
    );
    assert!(
        r.stdout.contains("(def ^{:extern true} c/buf S)"),
        "{}",
        r.stdout
    );
    assert!(
        r.stdout
            .contains("(def ^{:extern true} c/arr (array char 0))"),
        "{}",
        r.stdout
    );
    assert!(r.stderr.contains("warning[W017]"), "{}", r.stderr);
    let r = import_with(&dir, "#include \"g.h\"\nvoid *f(void) { return &bad; }\n");
    assert!(
        r.stderr
            .contains("a use of `bad`, a header's declaration left out"),
        "{}",
        r.stderr
    );
}

#[test]
fn a_foreign_global_is_written_once() {
    let r = cc(
        &["import"],
        "extern int e;\nextern int e;\nint f(void) { return e; }\n",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert_eq!(
        r.stdout.matches("(def ^{:extern true} c/e i32)").count(),
        1,
        "{}",
        r.stdout
    );
    let r = cc(
        &["import"],
        "int e = 3;\nextern int e;\nint f(void) { return e; }\n",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(!r.stdout.contains(":extern true"), "{}", r.stdout);
}

#[test]
fn conversion_functions_are_named_as_clang_names_them() {
    let r = cc(
        &["--language", "c++"],
        "struct B { int b; };\nstruct T { operator B (); operator B * (); operator int(); };\n",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    for name in ["cxx/_ZN1Tcv1BEv", "cxx/_ZN1TcvP1BEv", "cxx/_ZN1TcviEv"] {
        assert!(r.stdout.contains(name), "no {name} in\n{}", r.stdout);
    }
    let r = cc(
        &["--language", "c++", "import"],
        "template <class U> struct S { int f(); };\ntemplate <> int S<int>::f() { return 1; }\nint g() { S<int> s; return s.f(); }\n",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("cxx/_ZN1SIiE1fEv"), "{}", r.stdout);
}

#[test]
fn used_alias_targets_and_aggregate_values_are_reached() {
    let dir = headers(
        "roots",
        &[(
            "h.h",
            "static __attribute__((used)) int keep(int x) { return x; }\n\
             static int target(int x) { return x; }\n\
             static int agg(int x) { return x + 2; }\n\
             static int none(int x) { return x; }\n",
        )],
    );
    let r = import_with(
        &dir,
        "#include \"h.h\"\nint al(int) __attribute__((alias(\"target\")));\n\
         struct ops { int (*f)(int); int n; };\nstruct ops o = { agg, 1 };\n",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    for name in ["keep", "target", "agg"] {
        assert!(
            r.stdout.contains(&format!("(defn {name} ")),
            "no {name} in\n{}",
            r.stdout
        );
    }
    assert!(
        r.stdout
            .contains(";; not reached, not written: (defn none ..)"),
        "{}",
        r.stdout
    );
}

fn build_backend_tools() -> PathBuf {
    static BUILT: std::sync::Once = std::sync::Once::new();
    BUILT.call_once(|| {
        let status = std::process::Command::new(env!("CARGO"))
            .args(["build", "-q", "-p", "cap-lisp", "-p", "cap-as"])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .status()
            .unwrap();
        assert!(status.success(), "building cap-lisp/cap-as failed");
    });
    Path::new(env!("CARGO_BIN_EXE_cap-lang-cc"))
        .parent()
        .unwrap()
        .to_path_buf()
}

fn compile_lisp_to_object(dir: &Path, label: &str, lisp_text: &str) -> Vec<u8> {
    let bin = build_backend_tools();
    let lisp_path = dir.join(format!("{label}.lisp"));
    let asm_path = dir.join(format!("{label}.s.lisp"));
    let obj_path = dir.join(format!("{label}.o"));
    std::fs::write(&lisp_path, lisp_text).unwrap();
    let low = std::process::Command::new(bin.join("cap-lisp"))
        .args([
            "--target",
            "rv64imac",
            "--abi",
            "lp64",
            "--temp-dir",
            dir.to_str().unwrap(),
            "-o",
            asm_path.to_str().unwrap(),
            lisp_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        low.status.success(),
        "cap-lisp failed for {label}: {}",
        String::from_utf8_lossy(&low.stderr)
    );
    let assembled = std::process::Command::new(bin.join("cap-as"))
        .args([
            "--target",
            "rv64imac",
            "--abi",
            "lp64",
            "--temp-dir",
            dir.to_str().unwrap(),
            "-o",
            obj_path.to_str().unwrap(),
            asm_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        assembled.status.success(),
        "cap-as failed for {label}: {}",
        String::from_utf8_lossy(&assembled.stderr)
    );
    std::fs::read(&obj_path).unwrap()
}

#[test]
fn header_pruning_shrinks_c_lisp_and_preserves_object_parity() {
    let mut decl_header = String::new();
    for i in 0..80 {
        decl_header.push_str(&format!(
            "struct UnusedRec{i} {{ int a{i}; long b{i}; char c{i}[16]; }};\n\
             union UnusedUnion{i} {{ int x{i}; long y{i}; }};\n\
             typedef unsigned int unused_u32_{i};\n\
             enum UnusedEnum{i} {{ UNUSED_E_{i}_A = {i}, UNUSED_E_{i}_B = {j} }};\n\
             extern int unused_ext_{i};\n\
             extern int unused_proto_{i}(struct UnusedRec{i} *p);\n",
            j = i + 1000
        ));
    }
    decl_header.push_str(
        "struct Inner { int k; };\n\
         struct Outer { struct Inner in; int v; };\n\
         enum KeptEnum { KEPT_VAL = 17, OTHER_VAL = 99 };\n\
         extern int kept_ext;\n\
         static inline int kept_helper(struct Outer *o) { return o->in.k + o->v + KEPT_VAL; }\n\
         static __attribute__((used)) int pinned_used(int x) { return x + 1; }\n\
         static __attribute__((section(\".text.init\"))) int pinned_sec(int x) { return x + 2; }\n\
         [[cap::total, cap::requires(\"(>= x 0)\"), cap::ensures(\"(>= result x)\")]]\n\
         static inline int pinned_contract(int x) { return x; }\n",
    );

    let dir = headers("prune-c", &[("heavy.h", &decl_header)]);
    let src = "#include \"heavy.h\"\n\
               int entry(struct Outer *o) { return kept_helper(o) + kept_ext; }\n";
    let main_c = dir.join("main.c");
    std::fs::write(&main_c, src).unwrap();

    let pruned = cc(
        &[
            "-I",
            dir.to_str().unwrap(),
            "import",
            main_c.to_str().unwrap(),
        ],
        "",
    );
    assert_eq!(pruned.status, 0, "{}", pruned.stderr);

    let unpruned = cc(
        &[
            "-I",
            dir.to_str().unwrap(),
            "--no-prune-headers",
            "import",
            main_c.to_str().unwrap(),
        ],
        "",
    );
    assert_eq!(unpruned.status, 0, "{}", unpruned.stderr);

    assert!(
        pruned.stdout.len() * 5 < unpruned.stdout.len(),
        "expected pruned LISP ({} B) to be < 1/5 of unpruned ({} B)",
        pruned.stdout.len(),
        unpruned.stdout.len()
    );
    assert!(!pruned.stdout.contains("(record UnusedRec0 "));
    assert!(!pruned.stdout.contains("(union UnusedUnion0 "));
    assert!(!pruned.stdout.contains("(deftype unused_u32_0 "));
    assert!(!pruned.stdout.contains("(def ^:const UNUSED_E_0_A "));
    assert!(!pruned.stdout.contains("c/unused_ext_0"));

    assert!(
        pruned.stdout.contains("(record Inner "),
        "{}",
        pruned.stdout
    );
    assert!(
        pruned.stdout.contains("(record Outer "),
        "{}",
        pruned.stdout
    );
    assert!(pruned.stdout.contains("c/kept_ext"), "{}", pruned.stdout);
    assert!(
        pruned.stdout.contains("(defn kept_helper "),
        "{}",
        pruned.stdout
    );
    assert!(
        pruned.stdout.contains("(defn pinned_used "),
        "{}",
        pruned.stdout
    );
    assert!(
        pruned.stdout.contains("(defn pinned_sec "),
        "{}",
        pruned.stdout
    );
    assert!(
        pruned.stdout.contains("(defn pinned_contract "),
        "{}",
        pruned.stdout
    );

    let obj_pruned = compile_lisp_to_object(&dir, "c_pruned", &pruned.stdout);
    let obj_unpruned = compile_lisp_to_object(&dir, "c_unpruned", &unpruned.stdout);
    assert_eq!(
        obj_pruned, obj_unpruned,
        "pruned vs --no-prune-headers C .o output must be bit-for-bit identical"
    );

    // Also verify unused static inline helpers and static globals in headers are pruned by default
    // and retained with --no-prune-headers.
    let dir_s = headers(
        "prune-c-static",
        &[(
            "helpers.h",
            "static const int unused_stat = 9;\n\
             static inline int unused_inline_fn(int x) { return x + 1; }\n\
             static inline int used_inline_fn(int x) { return x + 2; }\n",
        )],
    );
    let sc = dir_s.join("u.c");
    std::fs::write(
        &sc,
        "#include \"helpers.h\"\nint main_fn(int x) { return used_inline_fn(x); }\n",
    )
    .unwrap();
    let p_s = cc(
        &[
            "-I",
            dir_s.to_str().unwrap(),
            "import",
            sc.to_str().unwrap(),
        ],
        "",
    );
    assert_eq!(p_s.status, 0, "{}", p_s.stderr);
    assert!(
        p_s.stdout
            .contains(";; not reached, not written: (defn unused_inline_fn ..)"),
        "{}",
        p_s.stdout
    );
    assert!(
        !p_s.stdout.contains("\n(defn unused_inline_fn "),
        "{}",
        p_s.stdout
    );
    assert!(!p_s.stdout.contains("unused_stat"), "{}", p_s.stdout);
    assert!(
        p_s.stdout.contains("\n(defn used_inline_fn "),
        "{}",
        p_s.stdout
    );
    let u_s = cc(
        &[
            "-I",
            dir_s.to_str().unwrap(),
            "--no-prune-headers",
            "import",
            sc.to_str().unwrap(),
        ],
        "",
    );
    assert_eq!(u_s.status, 0, "{}", u_s.stderr);
    assert!(
        u_s.stdout.contains("\n(defn unused_inline_fn "),
        "{}",
        u_s.stdout
    );
}

#[test]
fn header_pruning_shrinks_cpp_lisp_and_preserves_object_parity() {
    let mut big_hpp = String::new();
    for i in 0..40 {
        big_hpp.push_str(&format!(
            "struct UnusedBox{i} {{ int a; int b; }};\n\
             enum class UnusedTag{i} : int {{ Zero = 0, One = 1 }};\n"
        ));
    }
    big_hpp.push_str(
        "struct KeptPair { int x; int y; int total() const { return x + y; } };\n\
         inline int kept_cpp(const KeptPair *p) { return p->total() + 5; }\n",
    );

    let dir = headers("prune-cpp", &[("heavy.hpp", &big_hpp)]);
    let main_cc = dir.join("main.cc");
    std::fs::write(
        &main_cc,
        "#include \"heavy.hpp\"\n\
         extern \"C\" int run_cpp(const KeptPair *p) { return kept_cpp(p); }\n",
    )
    .unwrap();

    let pruned = cc(
        &[
            "--language",
            "c++",
            "-I",
            dir.to_str().unwrap(),
            "import",
            main_cc.to_str().unwrap(),
        ],
        "",
    );
    assert_eq!(pruned.status, 0, "{}", pruned.stderr);

    let unpruned = cc(
        &[
            "--language",
            "c++",
            "-I",
            dir.to_str().unwrap(),
            "--no-prune-headers",
            "import",
            main_cc.to_str().unwrap(),
        ],
        "",
    );
    assert_eq!(unpruned.status, 0, "{}", unpruned.stderr);

    assert!(
        pruned.stdout.len() * 3 < unpruned.stdout.len(),
        "expected pruned C++ LISP ({} B) to be < 1/3 of unpruned ({} B)",
        pruned.stdout.len(),
        unpruned.stdout.len()
    );
    assert!(!pruned.stdout.contains("(record UnusedBox0 "));
    assert!(!pruned.stdout.contains("(enum UnusedTag0 "));
    assert!(
        pruned.stdout.contains("(record KeptPair "),
        "{}",
        pruned.stdout
    );

    let obj_pruned = compile_lisp_to_object(&dir, "cpp_pruned", &pruned.stdout);
    let obj_unpruned = compile_lisp_to_object(&dir, "cpp_unpruned", &unpruned.stdout);
    assert_eq!(
        obj_pruned, obj_unpruned,
        "pruned vs --no-prune-headers C++ .o output must be bit-for-bit identical"
    );
}

#[test]
fn large_struct_graph_reachability_and_record_index_scale_linearly() {
    let mut big_hpp = String::new();
    // 250-deep chain of reachable structs (tests Worklist FIFO reachability without quadratic rescan)
    // plus 400 unused forward-declared + defined structs (tests HashIndex declare-record/named-record).
    for i in 0..400 {
        big_hpp.push_str(&format!(
            "struct UnusedNode{i};\n\
             struct UnusedNode{i} {{ int a; struct UnusedNode{i} *self_p; }};\n\
             typedef struct UnusedNode{i} UnusedAlias{i};\n\
             static inline int unused_fn_{i}(const UnusedAlias{i} *p) {{ return p->a; }}\n"
        ));
    }
    big_hpp.push_str("struct Chain0 { int leaf; };\n");
    for i in 1..250 {
        let prev = i - 1;
        big_hpp.push_str(&format!(
            "struct Chain{i};\n\
             struct Chain{i} {{ struct Chain{prev} *next; int tag; }};\n\
             typedef struct Chain{i} ChainAlias{i};\n"
        ));
    }
    big_hpp.push_str(
        "static inline int read_chain_top(const ChainAlias249 *p) { return p->tag; }\n",
    );

    let dir = headers("worklist-graph", &[("graph.hpp", &big_hpp)]);
    let main_cc = dir.join("main.cc");
    std::fs::write(
        &main_cc,
        "#include \"graph.hpp\"\n\
         extern \"C\" int entry(const ChainAlias249 *p) { return read_chain_top(p); }\n",
    )
    .unwrap();

    let pruned = cc(
        &[
            "--language",
            "c++",
            "-I",
            dir.to_str().unwrap(),
            "import",
            main_cc.to_str().unwrap(),
        ],
        "",
    );
    assert_eq!(pruned.status, 0, "{}", pruned.stderr);
    assert!(
        pruned.stdout.contains("(record Chain0 "),
        "transitive leaf Chain0 must remain reachable via Worklist"
    );
    assert!(
        pruned.stdout.contains("(record Chain249 "),
        "root Chain249 must remain reachable"
    );
    assert!(
        !pruned.stdout.contains("(record UnusedNode0 "),
        "unused header struct must be pruned"
    );
    assert!(
        !pruned.stdout.contains("(record UnusedNode399 "),
        "unused header struct 399 must be pruned"
    );

    let unpruned = cc(
        &[
            "--language",
            "c++",
            "-I",
            dir.to_str().unwrap(),
            "--no-prune-headers",
            "import",
            main_cc.to_str().unwrap(),
        ],
        "",
    );
    assert_eq!(unpruned.status, 0, "{}", unpruned.stderr);
    assert!(unpruned.stdout.contains("(record UnusedNode399 "));

    let obj_pruned = compile_lisp_to_object(&dir, "graph_pruned", &pruned.stdout);
    let obj_unpruned = compile_lisp_to_object(&dir, "graph_unpruned", &unpruned.stdout);
    assert_eq!(
        obj_pruned, obj_unpruned,
        "pruned vs unpruned large-struct-graph .o output must be bit-for-bit identical"
    );
}

#[test]
fn c_const_scalar_and_array_globals_mark_const_for_rodata() {
    let src = "const unsigned short mvm_undefined = 1;\n\
               static const unsigned short table[2] = { 1, 5 };\n\
               unsigned short pick(int i) { return i ? mvm_undefined : table[0]; }\n";
    let r = cc(&["--language", "c", "import"], src);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains("mvm_undefined") && r.stdout.contains(":cpp/const [0]"),
        "C const globals must carry :cpp/const [0] so stateless libraries place them in .rodata:\n{}",
        r.stdout
    );
}

#[test]
fn local_struct_direct_brace_init_in_function_template() {
    let src = "template<int A = 0, typename F, typename G>\n\
               static int spin(int x, F &&f, G &&g) {\n\
                 struct Args { F *fp; G *gp; } args{&f, &g};\n\
                 (void)args;\n\
                 return x;\n\
               }\n\
               int entry() {\n\
                 return spin<0>(7, []() {}, []() { return 1; });\n\
               }\n";
    let r = cc(&["--language", "c++", "import"], src);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("entry"), "{}", r.stdout);
}

#[test]
fn static_member_template_resolves_unqualified_sibling_static_for_decltype() {
    let src = "template<typename T> struct make_signed { using type = int; };\n\
               template<typename T> using make_signed_t = typename make_signed<T>::type;\n\
               template<typename WordT, unsigned Base>\n\
               struct Revoker {\n\
                 static WordT epoch_get() { return 0; }\n\
                 template<bool Partial = false>\n\
                 static unsigned finished(unsigned epoch) {\n\
                   auto cur = epoch_get();\n\
                   make_signed_t<decltype(cur)> dist = cur - epoch;\n\
                   return dist > 0;\n\
                 }\n\
               };\n\
               int entry() { return Revoker<unsigned, 1>::finished(0); }\n";
    let r = cc(&["--language", "c++", "import"], src);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains("make_signed<j>") && !r.stdout.contains("DT"),
        "decltype(auto) must resolve sibling static member return type concretely:\n{}",
        r.stdout
    );
}

#[test]
fn pointer_to_class_with_conversion_op_not_converted_for_void_ptr() {
    let src = "struct Base { unsigned char v; operator unsigned char() const { return v; } };\n\
               struct Atomic : Base {};\n\
               extern int check_raw(const volatile void *p, unsigned len);\n\
               template<typename T>\n\
               bool check_ref(T &ptr, unsigned len) {\n\
                 return check_raw(ptr, len) != 0;\n\
               }\n\
               bool entry(Atomic *a) {\n\
                 return check_ref(a, 1);\n\
               }\n";
    let r = cc(&["--language", "c++", "import"], src);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        !r.stdout.contains("(field (deref ptr) __base)")
            && !r.stdout.contains("cxx/_ZNK4BasecvhEv (")
            && r.stdout.contains("(cast (ptr u8) (deref ptr))"),
        "pointer to derived class with conversion operator must pass directly to const volatile void*:\n{}",
        r.stdout
    );
}

#[test]
fn c_functions_named_wave3_builtin_forms_escape_cleanly_through_cap_lisp() {
    let src = "enum { ok = 0, fail = 2, spawn = 3 };\n\
               extern char *getcwd(char *buf, unsigned long sz);\n\
               static char nullstr[1] = { 0 };\n\
               char *getpwd_like(void) {\n\
                 char *dir = getcwd((void *)0, 0);\n\
                 return dir ? dir : nullstr;\n\
               }\n\
               int handle(int x) { return x + fail + spawn; }\n\
               int old(int x) { return x + 4; }\n\
               int new(int x) { return x + 5; }\n\
               int ghost(int x) { return x + 6; }\n\
               int caller(int v) {\n\
                 return handle(v) + old(v) + new(v) + ghost(v);\n\
               }\n";
    let r = cc(&["import"], src);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("(def ^:const c/fail "), "{}", r.stdout);
    assert!(r.stdout.contains("(defn c/handle "), "{}", r.stdout);
    let dir = headers("wave3-c-names", &[]);
    let obj = compile_lisp_to_object(&dir, "wave3_c_names", &r.stdout);
    assert!(!obj.is_empty());
}

#[test]
fn one_past_end_pointer_arithmetic_not_rejected_by_octagon() {
    let src = "typedef unsigned long size_t;\n\
               char *end_ptr(char *buf, size_t size) {\n\
                 char *end = buf + size;\n\
                 return end;\n\
               }\n";
    let r = cc(&["import"], src);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(!r.stderr.contains("X002"), "{}", r.stderr);
}

#[test]
fn nullptr_bound_to_pointer_rvalue_ref_temp_is_typed() {
    let src = "struct Box { int x; };\n\
               struct Pair {\n\
                 Box *p;\n\
                 template<typename T>\n\
                 Pair(T &&v) : p(v) {}\n\
               };\n\
               Pair make_empty() { return Pair(nullptr); }\n";
    let r = cc(&["--language", "c++", "import"], src);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let dir = headers("nullptr-ref-temp", &[]);
    let obj = compile_lisp_to_object(&dir, "nullptr_ref_temp", &r.stdout);
    assert!(!obj.is_empty());
}

#[test]
fn ternary_nullopt_then_optional_returns_cleanly() {
    let src = "namespace std {\n\
               struct nullopt_t {};\n\
               inline constexpr nullopt_t nullopt{};\n\
               struct opt_base {\n\
                 union { char __null_state_; unsigned __val_; };\n\
                 bool __engaged_;\n\
               };\n\
               struct opt : opt_base {\n\
                 opt() {}\n\
                 opt(nullopt_t) {}\n\
                 opt(unsigned v) { __val_ = v; __engaged_ = true; }\n\
               };\n\
               }\n\
               std::opt claim_fn(unsigned claim) {\n\
                 return claim == 0 ? std::nullopt : std::opt{claim};\n\
               }\n";
    let r = cc(&["--language", "c++", "import"], src);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("claim_fn"), "{}", r.stdout);
    let dir = headers("ternary-nullopt", &[]);
    let obj = compile_lisp_to_object(&dir, "ternary_nullopt", &r.stdout);
    assert!(!obj.is_empty());
}

#[test]
fn local_struct_fields_inside_function_template_accessible_in_lambda() {
    let src = "template<unsigned short Spins = 0, typename Enable, typename Check>\n\
               static int spin_invoke(Enable &&enable, Check &&check) {\n\
                 struct CArgument {\n\
                   Enable *enable;\n\
                   Check *check;\n\
                 } cArgument{&enable, &check};\n\
                 auto run_enable = [](void *raw) {\n\
                   auto arguments = static_cast<CArgument *>(raw);\n\
                   (*static_cast<Enable *>(arguments->enable))();\n\
                 };\n\
                 auto run_check = [](void *raw) -> int {\n\
                   auto arguments = static_cast<CArgument *>(raw);\n\
                   return (*static_cast<Check *>(arguments->check))();\n\
                 };\n\
                 run_enable(&cArgument);\n\
                 return run_check(&cArgument) + Spins;\n\
               }\n\
               int entry() {\n\
                 int hit = 0;\n\
                 return spin_invoke<0>([&]() { hit = 42; }, [&]() { return hit; });\n\
               }\n";
    let r = cc(&["--language", "c++", "import"], src);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let dir = headers("local-struct-template", &[]);
    let obj = compile_lisp_to_object(&dir, "local_struct_template", &r.stdout);
    assert!(!obj.is_empty());
}

#[test]
fn is_convertible_rejects_void_ptr_to_typed_ptr_and_sealed_capability() {
    let src = "namespace std {\n\
               template<typename T, typename U>\n\
               inline constexpr bool is_convertible_v = __is_convertible_to(T, U);\n\
               template<typename T, typename U>\n\
               inline constexpr bool is_same_v = __is_same(T, U);\n\
               }\n\
               static_assert(!std::is_convertible_v<void *, int *>);\n\
               static_assert(std::is_convertible_v<int *, void *>);\n\
               template<typename T, bool IsSealed = false>\n\
               struct Cap {\n\
                 T *ptr;\n\
                 template<typename U = T>\n\
                   requires (!std::is_same_v<U, void> && !IsSealed)\n\
                 operator U *() const { return ptr; }\n\
                 operator void *() const { return ptr; }\n\
               };\n\
               static_assert(std::is_convertible_v<Cap<int, false>, int *>);\n\
               static_assert(!std::is_convertible_v<Cap<int, true>, int *>);\n\
               int ok() { return 1; }\n";
    let r = cc(&["--language", "c++", "import"], src);
    assert_eq!(r.status, 0, "{}", r.stderr);
}

#[test]
fn always_inline_function_template_hoisted_before_caller() {
    let src = "template<typename T>\n\
               __attribute__((always_inline)) static T inner_add(T a, T b) {\n\
                 return a + b;\n\
               }\n\
               template<auto Fn, typename... Args>\n\
               __attribute__((always_inline)) auto wrap_call(Args &&...args) {\n\
                 return Fn(args...);\n\
               }\n\
               int caller(int x) {\n\
                 return wrap_call<inner_add<int>>(x, 5);\n\
               }\n";
    let r = cc(&["--language", "c++", "import"], src);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let inner_pos = r.stdout.find("(defn cxx/_Z9inner_addIiET_S0_S0_ ");
    let caller_pos = r.stdout.find("(defn cxx/_Z6calleri ");
    assert!(
        inner_pos.is_some() && caller_pos.is_some() && inner_pos < caller_pos,
        "always_inline template must be hoisted before caller so cap-lisp inlines it:\n{}",
        r.stdout
    );
}

#[test]
fn magic_enum_enum_switch_dispatches_generic_lambda_and_specialization() {
    let src = "namespace std {\n\
               template<typename T, T v>\n\
               struct integral_constant {\n\
                 static constexpr T value = v;\n\
                 using value_type = T;\n\
                 constexpr operator value_type() const noexcept { return value; }\n\
               };\n\
               }\n\
               namespace magic_enum {}\n\
               namespace {\n\
               enum Exports { Print = 1, Load = 2 };\n\
               template<Exports E>\n\
               int exported_fn(int x) { return x + (int)E; }\n\
               template<>\n\
               int exported_fn<Print>(int x) { return x + 100; }\n\
               int resolve_import(int id, int (**out)(int)) {\n\
                 return magic_enum::enum_switch(\n\
                   [&](auto val) {\n\
                     constexpr Exports Export = val;\n\
                     *out = exported_fn<Export>;\n\
                     return 0;\n\
                   },\n\
                   Exports(id),\n\
                   -1);\n\
               }\n\
               }\n\
               int run(int id, int (**out)(int)) {\n\
                 return ::resolve_import(id, out);\n\
               }\n";
    let r = cc(&["--language", "c++", "import"], src);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains("cxx/_Z3runiPPFiiE") && r.stdout.contains("resolve_import"),
        "expected run and resolve_import:\n{}",
        r.stdout
    );
    assert!(
        r.stdout.contains("exported_fn"),
        "expected exported_fn instantiation:\n{}",
        r.stdout
    );
}

#[test]
fn variable_template_explicit_specialization_as_fn_nttp() {
    let src = "namespace {\n\
               enum Exports { A = 1, B = 2 };\n\
               template<auto Fn>\n\
               int call_export(int x) { return Fn(x); }\n\
               template<Exports>\n\
               constexpr static decltype(nullptr) ExportedFn = nullptr;\n\
               int impl_a(int x) { return x + 10; }\n\
               template<>\n\
               constexpr auto ExportedFn<A> = impl_a;\n\
               template<Exports E>\n\
               int dispatch(int x) { return call_export<ExportedFn<E>>(x); }\n\
               }\n\
               int run(int x) { return dispatch<A>(x); }\n";
    let r = cc(&["--language", "c++", "import"], src);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains("impl_a") && !r.stdout.contains("call_exportIL3i320EE"),
        "expected ExportedFn<A> to resolve to impl_a:\n{}",
        r.stdout
    );
}

#[test]
fn nullptr_lambda_return_converts_to_typed_pointer() {
    let src = "namespace std {\n\
               template<typename T, typename U>\n\
               inline constexpr bool is_convertible_v = __is_convertible_to(T, U);\n\
               template<typename F, typename... Args>\n\
               struct invoke_result { using type = decltype(((F(*)())0)()(((Args(*)())0)()...)); };\n\
               template<typename F, typename... Args>\n\
               using invoke_result_t = typename invoke_result<F, Args...>::type;\n\
               }\n\
               auto make_null = [](int) { return nullptr; };\n\
               static_assert(std::is_convertible_v<decltype(make_null(0)), int *>);\n\
               static_assert(!std::is_convertible_v<void *, int *>);\n\
               int *f(int x) { return make_null(x); }\n";
    let r = cc(&["--language", "c++", "import"], src);
    assert_eq!(r.status, 0, "{}", r.stderr);
}

#[test]
fn std_apply_unpacks_tuple_and_pair_arguments() {
    let src = "namespace std {\n\
               template<typename A, typename B> struct pair { A first; B second; };\n\
               template<unsigned I, typename A, typename B>\n\
               auto &get(pair<A, B> &p) {\n\
                 if constexpr (I == 0) return p.first;\n\
                 else return p.second;\n\
               }\n\
               }\n\
               int add(int a, int b) { return a + b; }\n\
               int run() {\n\
                 std::pair<int, int> p{3, 4};\n\
                 return std::apply(add, p);\n\
               }\n";
    let r = cc(&["--language", "c++", "import"], src);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains("cxx/_Z3addii"),
        "expected std::apply to invoke add:\n{}",
        r.stdout
    );
}

#[test]
fn std_apply_inside_template_with_dependent_tuple_typedef() {
    let src = "namespace std {\n\
               template<typename A, typename B> struct pair { A first; B second; };\n\
               template<unsigned I, typename A, typename B>\n\
               auto &get(pair<A, B> &p) {\n\
                 if constexpr (I == 0) return p.first;\n\
                 else return p.second;\n\
               }\n\
               }\n\
               int add(int a, int b) { return a + b; }\n\
               template<auto Fn>\n\
               int call_export() {\n\
                 using PairType = std::pair<int, int>;\n\
                 PairType args{10, 20};\n\
                 return std::apply(Fn, args);\n\
               }\n\
               int run() { return call_export<add>(); }\n";
    let r = cc(&["--language", "c++", "import"], src);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains("cxx/_Z3addii"),
        "expected template std::apply to realise typedef and invoke add:\n{}",
        r.stdout
    );
}

#[test]
fn template_parameter_named_like_outer_class_template_does_not_shadow() {
    let src = "namespace ns {\n\
               template<typename... Ts> struct box { int v; };\n\
               template<unsigned I, typename... Ts>\n\
               int &get(box<Ts...> &b) { return b.v; }\n\
               }\n\
               template<typename Box>\n\
               void fill(Box &box) {\n\
                 ns::get<0>(box) = 7;\n\
               }\n\
               int run() {\n\
                 ns::box<int, int> b{0};\n\
                 fill(b);\n\
                 return b.v;\n\
               }\n";
    let r = cc(&["--language", "c++", "import"], src);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains("cxx/_Z4fillIN2ns3boxIJiiEEEEvRT_")
            || r.stdout.contains("cxx/_Z4fillIN2ns3boxIiiEEEvRT_"),
        "expected fill<ns::box<int, int>> to instantiate cleanly:\n{}",
        r.stdout
    );
}

#[test]
fn lambda_auto_return_skips_nested_inline_template_defn() {
    let src = "struct Tag { int x; };\n\
               struct Box {\n\
                 int v;\n\
                 template<typename T>\n\
                 __attribute__((always_inline)) Tag helper() const { return Tag{v}; }\n\
               };\n\
               struct Pair { int a; int b; };\n\
               static auto res = []() {\n\
                 Box b{5};\n\
                 Tag t = b.helper<int>();\n\
                 return Pair{t.x, 9};\n\
               }();\n\
               int check() { return res.a + res.b; }\n";
    let r = cc(&["--language", "c++", "import"], src);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains("Pair"),
        "expected lambda return type to deduce Pair, not nested Tag:\n{}",
        r.stdout
    );
}

#[test]
fn member_variable_template_struct_nttp_with_method_call_initializer() {
    let src = "struct PSet {\n\
                 int bits;\n\
                 constexpr PSet without(int x) const { return PSet{bits & ~x}; }\n\
                 constexpr bool can_derive_from(PSet other) const { return (bits & ~other.bits) == 0; }\n\
               };\n\
               struct Root {\n\
                 enum class ISAType { RW };\n\
                 enum class Type { RWGlobal };\n\
                 template<ISAType> static constexpr int ArchitecturalPermissions = 0;\n\
                 template<> static constexpr PSet ArchitecturalPermissions<ISAType::RW> = { 7 };\n\
                 template<Type> static constexpr PSet Permissions = { 0 };\n\
                 template<> static constexpr PSet Permissions<Type::RWGlobal> =\n\
                   ArchitecturalPermissions<ISAType::RW>.without(1);\n\
                 template<PSet Derived, PSet Original>\n\
                 static constexpr void check_permissions() {\n\
                   static_assert(Derived.can_derive_from(Original));\n\
                 }\n\
                 template<Type T, PSet Req>\n\
                 static int build_from_root() {\n\
                   check_permissions<Req, Permissions<T>>();\n\
                   return Req.bits;\n\
                 }\n\
               };\n\
               int run() { return Root::build_from_root<Root::Type::RWGlobal, PSet{6}>(); }\n";
    let r = cc(&["--language", "c++", "import"], src);
    assert_eq!(r.status, 0, "{}", r.stderr);
}

#[test]
fn std_apply_unpacks_variadic_tuple_pack_arguments() {
    let src = "namespace std {\n\
               template<typename... Ts> struct tuple { int a; int b; };\n\
               template<unsigned I, typename... Ts>\n\
               int &get(tuple<Ts...> &t) {\n\
                 if constexpr (I == 0) return t.a;\n\
                 else return t.b;\n\
               }\n\
               }\n\
               int add(int x, int y) { return x + y; }\n\
               int run() {\n\
                 std::tuple<int, int> t{4, 5};\n\
                 return std::apply(add, t);\n\
               }\n";
    let r = cc(&["--language", "c++", "import"], src);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains("cxx/_Z3addii"),
        "expected std::apply to unpack 2-element variadic tuple pack and call add:\n{}",
        r.stdout
    );
}

#[test]
fn default_construct_class_with_only_copy_and_move_constructors() {
    let src = "struct Pair {\n\
                 int a;\n\
                 int b;\n\
                 Pair(const Pair &) = default;\n\
                 Pair(Pair &&) = default;\n\
               };\n\
               int run(int x, int y) {\n\
                 Pair p;\n\
                 p.a = x;\n\
                 p.b = y;\n\
                 return p.a + p.b;\n\
               }\n";
    let r = cc(&["--language", "c++", "import"], src);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        !r.stdout.contains("left out") && r.stdout.contains("cxx/_Z3runii"),
        "expected Pair default-init not to invoke move/copy constructor with 0 args:\n{}",
        r.stdout
    );
}

#[test]
fn deducing_this_chained_rvalue_with_in_constexpr_lambda() {
    let src = "struct Base {\n\
                 int v;\n\
                 template<typename F, typename Self>\n\
                 constexpr Self with(this Self &&self, F f) {\n\
                   return Self{self.v + (int)f};\n\
                 }\n\
               };\n\
               struct Ctrl : Base {\n\
                 struct Scalar { int x; operator int() const { return x; } };\n\
                 enum class Drive { Down = 0, Up = 1 };\n\
                 constexpr Ctrl(int v) : Base{v} {}\n\
               };\n\
               constexpr static Ctrl C0{0};\n\
               constexpr static auto C1a = []() {\n\
                 return C0.with(Ctrl::Scalar{7}).with(Ctrl::Drive::Up);\n\
               }();\n\
               int run() { return C1a.v; }\n";
    let r = cc(&["--language", "c++", "import"], src);
    assert_eq!(r.status, 0, "{}", r.stderr);
}

#[test]
fn constexpr_local_lambda_does_not_eat_trailing_semicolon() {
    let src = "int run(int x, int y) {\n\
                 constexpr auto Normalise = [](int &value, int &next, int base) {\n\
                   next += (value / base);\n\
                   value %= base;\n\
                 };\n\
                 constexpr auto Check = [=](int value, int next, int base) {\n\
                   Normalise(value, next, base);\n\
                   return (next * base) + value;\n\
                 };\n\
                 static_assert(Check(130, 5, 60) == 430);\n\
                 Normalise(x, y, 60);\n\
                 return y * 60 + x;\n\
               }\n";
    let r = cc(&["--language", "c++", "import"], src);
    assert_eq!(r.status, 0, "{}", r.stderr);
}

#[test]
fn gnu_stmt_expr_with_auto_template_keeps_defn_at_top_level() {
    let src = "template<typename T> auto id(T x) { return x; }\n\
               int run() {\n\
                 int y = ({\n\
                   int z = id<int>(42);\n\
                   z;\n\
                 });\n\
                 return y;\n\
               }\n";
    let r = cc(&["--language", "c++", "import"], src);
    assert_eq!(r.status, 0, "{}", r.stderr);
}

#[test]
fn typedef_class_passed_to_forwarding_ref_does_not_invoke_template_ctor() {
    let src = "template<typename C>\n\
               struct BasicStr {\n\
                 const C *p;\n\
                 template<typename T = int>\n\
                 BasicStr(const C *s) : p(s) {}\n\
                 const C *c_str() const { return p; }\n\
               };\n\
               using Str = BasicStr<char>;\n\
               template<typename... Args>\n\
               void sink(const char *fmt, Args &&...args) {}\n\
               void run() {\n\
                 const Str s(\"hi\");\n\
                 sink(\"{}\", s);\n\
               }\n";
    let r = cc(&["--language", "c++", "import"], src);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        !r.stdout.contains("left out") && r.stdout.contains("cxx/_Z3runv"),
        "expected const typedef Str passed to forwarding ref not to invoke template ctor:\n{}",
        r.stdout
    );
}

#[test]
fn libcall_defined_after_block_scope_extern_c_proto_gets_cpp_mangled() {
    let src = "extern \"C\" {\n\
               struct OnceState { int v; };\n\
               static inline int run_once(struct OnceState *state, void (*cb)()) {\n\
                 int __attribute__((cheriot_libcall)) run_once_slow_path(struct OnceState *state, void (*cb)());\n\
                 return run_once_slow_path(state, cb);\n\
               }\n\
               }\n\
               int __attribute__((cheriot_libcall)) run_once_slow_path(struct OnceState *state, void (*cb)()) {\n\
                 if (state->v == 0) { cb(); state->v = 1; }\n\
                 return 0;\n\
               }\n";
    let r = cc(&["--target", "rv32emc_xcheriot", "--language", "c++", "import"], src);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains("(defn run_once_slow_path")
            && r.stdout.contains(":cpp/mangled \"_Z18run_once_slow_pathP9OnceStatePFvvE\""),
        "expected libcall definition after block-scope extern \"C\" proto to carry :cpp/mangled:\n{}",
        r.stdout
    );
}

#[test]
fn member_template_fallback_preserves_member_access_arguments() {
    let src = "struct Box { void **p; void **q; };\n\
               struct Vec {\n\
                 void assign(unsigned n, void *const &v) {}\n\
                 void assign(int one) {}\n\
                 template<typename It>\n\
                 void assign(It first, It last) {}\n\
               };\n\
               void run(Vec &v, Box &b) {\n\
                 v.assign(b.p, b.q);\n\
               }\n";
    let r = cc(&["--language", "c++", "import"], src);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains("cxx/_ZN3Vec6assignIPPvEEvT_S3_"),
        "expected member template fallback to deduce void** cleanly from b.p, b.q:\n{}",
        r.stdout
    );
}

#[test]
fn operator_eq_nonconst_lref_falls_back_to_conversion_operator() {
    let src = "template<typename T>\n\
               struct Pointer {\n\
                 T *&ref;\n\
                 Pointer(T *&r) : ref(r) {}\n\
                 operator T *() { return ref; }\n\
                 bool operator==(Pointer &p) { return ref == p.ref; }\n\
               };\n\
               bool check() {\n\
                 int x = 42;\n\
                 int *xp = &x;\n\
                 Pointer<int> p{xp};\n\
                 return p == xp;\n\
               }\n";
    let r = cc(&["--language", "c++", "import"], src);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains("(eq (cxx/_ZN7PointerIiEcvPiEv"),
        "expected p == xp to use conversion operator T*() instead of Pointer::operator==(Pointer&):\n{}",
        r.stdout
    );
    assert!(
        !r.stdout.contains("_ZN7PointerIiEeqERS0_"),
        "must not call Pointer::operator==(Pointer&) with int*:\n{}",
        r.stdout
    );
}

#[test]
fn defer_cross_tu_warnings_suppresses_header_w017_but_keeps_primary_w017_w018_and_x005() {
    let dir = headers(
        "defer-w017",
        &[
            (
                "c_hdr.h",
                "struct Incomplete;\nstruct Incomplete hdr_bad;\nextern int hdr_ok;\n",
            ),
            (
                "cxx_hdr.hpp",
                "template <typename... Ts> struct PackHolder {};\ninline int hdr_val() { return 7; }\n",
            ),
        ],
    );

    // 1. C included header uncovered declaration: suppressed under --defer-cross-tu-warnings,
    //    ;; left out comment preserved in .lisp, and actual use still fails immediately with X005.
    let c_def = cc(
        &[
            "-I",
            dir.to_str().unwrap(),
            "--defer-cross-tu-warnings",
            "import",
        ],
        "#include \"c_hdr.h\"\nint main_fn(void) { return hdr_ok; }\n",
    );
    assert_eq!(c_def.status, 0, "{}", c_def.stderr);
    assert!(
        !c_def.stderr.contains("W017"),
        "header W017 must be suppressed under --defer-cross-tu-warnings:\n{}",
        c_def.stderr
    );
    assert!(
        c_def
            .stdout
            .contains(";; left out, not covered: (def hdr_bad ..)"),
        "emitted .lisp must still record left-out header item:\n{}",
        c_def.stdout
    );

    let c_use = cc(
        &[
            "-I",
            dir.to_str().unwrap(),
            "--defer-cross-tu-warnings",
            "import",
        ],
        "#include \"c_hdr.h\"\nvoid *use_bad(void) { return &hdr_bad; }\n",
    );
    assert_ne!(
        c_use.status, 0,
        "actual use of uncovered header item must fail immediately"
    );
    assert!(c_use.stderr.contains("X005"), "{}", c_use.stderr);

    // 2. C++ included header W017 is emitted normally, suppressed under --defer-cross-tu-warnings,
    //    while primary-file W017 remains immediate!
    let cxx_hdr_normal = cc(
        &["-I", dir.to_str().unwrap(), "--language", "c++", "import"],
        "#include \"cxx_hdr.hpp\"\nint ok_fn() { return hdr_val(); }\n",
    );
    assert_eq!(cxx_hdr_normal.status, 0, "{}", cxx_hdr_normal.stderr);
    assert!(
        cxx_hdr_normal.stderr.contains("W017"),
        "without --defer-cross-tu-warnings, C++ header uncovered declaration emits W017:\n{}",
        cxx_hdr_normal.stderr
    );

    let cxx_hdr_only = cc(
        &[
            "-I",
            dir.to_str().unwrap(),
            "--language",
            "c++",
            "--defer-cross-tu-warnings",
            "import",
        ],
        "#include \"cxx_hdr.hpp\"\nint ok_fn() { return hdr_val(); }\n",
    );
    assert_eq!(cxx_hdr_only.status, 0, "{}", cxx_hdr_only.stderr);
    assert!(
        !cxx_hdr_only.stderr.contains("W017"),
        "C++ #include header W017 must be suppressed under --defer-cross-tu-warnings:\n{}",
        cxx_hdr_only.stderr
    );

    let cxx_primary = cc(
        &["--language", "c++", "--defer-cross-tu-warnings", "import"],
        "template <typename... Ts> struct PrimaryPack {};\nint ok_fn() { return 0; }\n",
    );
    assert_eq!(cxx_primary.status, 0, "{}", cxx_primary.stderr);
    assert!(
        cxx_primary.stderr.contains("W017"),
        "primary-file W017 must remain immediate under --defer-cross-tu-warnings:\n{}",
        cxx_primary.stderr
    );
}
