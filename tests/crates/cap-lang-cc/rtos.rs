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
