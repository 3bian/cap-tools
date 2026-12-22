// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub const X003_UNKNOWN_FUNCTION: &str = "(declare register_cb [p (ptr u8)] unit)
(defn f [] unit
  (let [p (the (ptr u8) (c/malloc (the usize 4)))]
    (register_cb p)
    (c/free p)))
";

pub const X004_MISSING_BOUND: &str = "(defn f [buf (ptr u8), n usize] unit
  (let [^:mut i (the usize 0)]
    (while (lt i n)
      (set! (index buf i) (the u8 0))
      (set! i (add.trap i 1)))))
";

pub const X004_UNKNOWN_ALLOCATOR: &str = "(declare my_alloc {:returns :owned} [n usize] (ptr u8))
(declare my_free {:frees [p]} [p (ptr u8)] unit)
(defn f [] u8
  (let [p (the (ptr u8) (my_alloc (the usize 4)))
        v (index p 0)]
    (my_free p)
    v))
";

pub const X003_INTEGER_CAST: &str = "(defn f [] u8
  (let [p (the (ptr u8) (c/malloc (the usize 4)))
        q (the (ptr u8) (cast (ptr u8) (cast usize p)))
        v (index p 0)]
    (c/free p)
    v))
";

pub const X004_HAND_BUILT: &str = "(record vec [data (ptr u8), len usize])
(defn f [v (ptr vec) {:counted-by 1}, i usize] u8
  (if (lt i (field (deref v) len))
    (index (field (deref v) data) i)
    (the u8 0)))
";

pub const X003_ESCAPING: &str = "(defn f [c bool] u8
  (let [p (the (ptr u8) (c/malloc (the usize 4)))
        q (the (ptr u8) (c/malloc (the usize 4)))
        r (if c p q)]
    (c/free p)
    (let [v (index r 0)]
      (c/free q)
      v)))
";

pub const X003_ASSEMBLY: &str = "(defn f [] unit
  (let [p (the (ptr u8) (c/malloc (the usize 4)))]
    (asm {} [p] (nop))
    (c/free p)))
";

pub const W030_CONDITIONAL_LEAK: &str = "(defn f [c bool] unit
  (let [p (the (ptr u8) (c/malloc (the usize 8)))]
    (if c (return))
    (c/free p)))
";

pub const W031_ESCAPING_OWNER: &str = "(declare keep_ptr {:retains [p]} [p (ptr u8)] unit)
(defn f [] unit
  (let [p (the (ptr u8) (c/malloc (the usize 8)))]
    (keep_ptr p)))
";

pub const W032_ALLOCATOR_MISMATCH: &str = "(declare c/fopen {:abi :c, :retains :none, :acquires :file, :destructor c/fclose, :returns :owned} [path (ptr u8), mode (ptr u8)] (ptr u8))
(defn f [path (ptr u8) {:zero-terminated true}, mode (ptr u8) {:zero-terminated true}] unit
  (let [fp (the (ptr u8) (c/fopen path mode))]
    (c/free fp)))
";

pub const W033_LONGJMP_BYPASS: &str =
    "(declare c/longjmp {:abi :c, :retains :none} [env (ptr u8), val i32] unit)
(defn f [env (ptr u8) {:counted-by 1}] unit
  (let [p (the (ptr u8) (c/malloc (the usize 8)))]
    (c/longjmp env (the i32 1))
    (c/free p)))
";

pub const W034_UNKNOWN_DESTRUCTOR: &str =
    "(declare make_handle {:returns :owned, :result-size (bytes n)} [n usize] (ptr u8))
(defn f [] unit
  (let [h (the (ptr u8) (make_handle (the usize 8)))]
    unit))
";

pub const X001: &str = "(defn f [] u8
  (let [p (the (ptr u8) (c/malloc (the usize 4)))]
    (c/free p)
    (index p 0)))
";

pub const X002: &str = "(defn f [] unit
  (let [p (the (ptr u8) (c/malloc (the usize 4)))]
    (set! (index p 4) (the u8 0))
    (c/free p)))
";

fn source_of(reason: &str) -> &'static str {
    match reason {
        "unknown-function" => X003_UNKNOWN_FUNCTION,
        "unknown-allocator" => X004_UNKNOWN_ALLOCATOR,
        "integer-cast" => X003_INTEGER_CAST,
        "missing-bound" => X004_MISSING_BOUND,
        "hand-built-container" => X004_HAND_BUILT,
        "escaping-alias" => X003_ESCAPING,
        "assembly" => X003_ASSEMBLY,
        "conditional-leak" => W030_CONDITIONAL_LEAK,
        "escaping-owner" => W031_ESCAPING_OWNER,
        "allocator-mismatch" => W032_ALLOCATOR_MISMATCH,
        "longjmp-bypass" => W033_LONGJMP_BYPASS,
        "unknown-destructor" => W034_UNKNOWN_DESTRUCTOR,
        "X001" => X001,
        "X002" => X002,
        _ => panic!("no case for {reason}: add one"),
    }
}

const FLAGS: [(&str, &[&str]); 4] = [
    ("none", &[]),
    ("ignore-temporal", &["--ignore-temporal"]),
    ("ignore-spatial", &["--ignore-spatial"]),
    ("ignore-both", &["--ignore-temporal", "--ignore-spatial"]),
];

const STRICT_FLAGS: [(&str, &[&str]); 6] = [
    ("strict", &["--strict-safety"]),
    (
        "strict-ignore-temporal",
        &["--strict-safety", "--ignore-temporal"],
    ),
    (
        "strict-ignore-spatial",
        &["--strict-safety", "--ignore-spatial"],
    ),
    ("strict-ignore-raii", &["--strict-safety", "--ignore-raii"]),
    (
        "strict-ignore-ts",
        &["--strict-safety", "--ignore-temporal", "--ignore-spatial"],
    ),
    (
        "strict-ignore-all",
        &[
            "--strict-safety",
            "--ignore-temporal",
            "--ignore-spatial",
            "--ignore-raii",
        ],
    ),
];

fn rows(head: &str) -> Vec<String> {
    let table = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tables/infer/reasons.lisp"
    ))
    .unwrap();
    let prefix = format!("({head} ");
    table
        .lines()
        .filter(|l| l.starts_with(&prefix))
        .map(|l| l[prefix.len()..].split(' ').next().unwrap().to_string())
        .collect()
}

#[test]
fn every_reason_under_every_flag() {
    let reasons = rows("reason");
    assert_eq!(reasons.len(), 12);
    for reason in &reasons {
        let warn = crate::infer(
            &format!("cov-{reason}-default"),
            &crate::module(source_of(reason)),
            &[],
        );
        let mine: Vec<String> = warn
            .diagnostics()
            .into_iter()
            .filter(|l| l.contains(&format!(":reason [:{reason} ")))
            .collect();
        assert!(!mine.is_empty(), "{reason} default: {}", warn.report);
        assert_eq!(warn.status, 0, "{reason} default: {}", warn.report);
        for l in &mine {
            assert!(l.contains(":level :warning"), "{reason} default: {l}");
            assert!(l.contains(":enforced-by :none"), "{reason} default: {l}");
        }

        for (label, flags) in STRICT_FLAGS {
            let r = crate::infer(
                &format!("cov-{reason}-{label}"),
                &crate::module(source_of(reason)),
                flags,
            );
            let mine: Vec<String> = r
                .diagnostics()
                .into_iter()
                .filter(|l| l.contains(&format!(":reason [:{reason} ")))
                .collect();
            assert!(!mine.is_empty(), "{reason} {label}: {}", r.report);
            let mut errors = 0;
            let mut wrapped_warnings = 0;
            let mut unignored_checked = false;
            for l in r.diagnostics() {
                let temporal = l.contains(":kind :temporal");
                let spatial = l.contains(":kind :spatial");
                let raii = l.contains(":kind :raii");
                let ignored = if temporal {
                    flags.contains(&"--ignore-temporal")
                } else if spatial {
                    flags.contains(&"--ignore-spatial")
                } else if raii {
                    flags.contains(&"--ignore-raii")
                } else {
                    false
                };
                if l.contains(":code W020,") || l.contains(":code W022,") {
                    if ignored {
                        wrapped_warnings += 1;
                    } else {
                        unignored_checked = true;
                    }
                    continue;
                }
                let warning = l.contains(":level :warning");
                assert_eq!(warning, ignored, "{reason} {label}: {l}");
                if warning {
                    if temporal || spatial {
                        wrapped_warnings += 1;
                    }
                } else {
                    errors += 1;
                }
            }
            assert_eq!(
                r.status,
                (errors > 0) as i32,
                "{reason} {label}: {}",
                r.report
            );
            assert_eq!(
                r.output.contains("(unsafe {:ignore "),
                errors == 0 && !unignored_checked && wrapped_warnings > 0,
                "{reason} {label}: {}",
                r.output
            );
            assert!(
                r.report.ends_with("})\n")
                    && r.report.lines().last().unwrap().starts_with("(summary ")
            );
        }
    }
}

#[test]
fn every_violation_under_every_flag() {
    let violations = rows("violation");
    assert_eq!(violations, ["X001", "X002"]);
    for code in &violations {
        for (label, flags) in FLAGS {
            let r = crate::infer(
                &format!("cov-{code}-{label}"),
                &crate::module(source_of(code)),
                flags,
            );
            assert_eq!(r.count(code), 1, "{code} {label}: {}", r.report);
            assert!(r.lines(code)[0].contains(":level :error"));
            assert_eq!(r.status, 1);
            assert!(!r.output.contains("(unsafe"), "{}", r.output);
        }
    }
}
