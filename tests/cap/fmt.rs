// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{cap, scratch, text};
use std::path::Path;

fn fmt(dir: &Path, name: &str, source: &[u8]) -> Vec<u8> {
    std::fs::write(dir.join(name), source).unwrap();
    let r = cap(dir, &["fmt", name]);
    assert_eq!(r.status.code(), Some(0), "{}", text(&r.stderr));
    r.stdout
}

#[test]
fn lays_out_by_depth_and_keeps_comments_and_strings() {
    let dir = scratch("fmt");
    let source = b"\n\n(defn f [a i32]   \n      i32\n\n\n   ;; a comment  \n(let [s \"two\n   lines  \"] #\\( (g a)\n  ))  \n#| block\n   kept  |#\n(x)";
    let out = fmt(&dir, "a.lisp", source);
    assert_eq!(
        text(&out),
        "(defn f [a i32]\n  i32\n\n  ;; a comment\n  (let [s \"two\n   lines  \"] #\\( (g a)\n  ))\n#| block\n   kept  |#\n(x)\n"
    );
    let out = fmt(&dir, "b.lisp", b"(a #;(b \"c\n d\")\n   e #\\ \n   f)\n");
    assert_eq!(text(&out), "(a #;(b \"c\n d\")\n  e #\\ \n  f)\n");
}

#[test]
fn keeps_the_tree_and_settles_in_one_run() {
    let dir = scratch("fmt-corpus");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    let mut folders = vec![root.join("tables"), root.join("tests/cap-lisp/data")];
    while let Some(folder) = folders.pop() {
        for e in std::fs::read_dir(&folder).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                folders.push(p);
            } else if p.extension().is_some_and(|x| x == "lisp") {
                files.push(p);
            }
        }
    }
    files.sort();
    assert!(files.len() > 100, "{}", files.len());
    let mut compared = 0;
    for (k, p) in files.iter().enumerate() {
        let source = std::fs::read(p).unwrap();
        let Ok(before) = crate::reader::forms(&source) else {
            continue;
        };
        let once = fmt(&dir, &format!("{k}.lisp"), &source);
        let after = crate::reader::forms(&once).unwrap_or_else(|e| panic!("{p:?}: {e}"));
        assert!(before == after, "{p:?}: the tree changed");
        let twice = fmt(&dir, &format!("{k}.again.lisp"), &once);
        assert!(once == twice, "{p:?}: a second run changed it");
        compared += 1;
    }
    println!("{compared} of {} files compared", files.len());
    assert!(compared > 100, "only {compared} files read");
}

fn fmt_pretty(dir: &Path, name: &str, source: &[u8]) -> Vec<u8> {
    std::fs::write(dir.join(name), source).unwrap();
    let r = cap(dir, &["fmt", "--pretty", name]);
    assert_eq!(r.status.code(), Some(0), "{}", text(&r.stderr));
    r.stdout
}

#[test]
fn separates_top_level_definitions_and_keeps_attached_comments_and_locs() {
    let dir = scratch("fmt-defs");
    let source = b"\
;; file header
(ns demo)
;; doc for Point
(loc \"demo.c\" 1 1)
(record Point {:repr :c} [x i32, y i32])
(variant Shape [Circle i32, Rect i32])
;; doc for Color
(enum Color [Red 0, Blue 1])
(loc \"demo.c\" 10 1)
(defn add [a i32, b i32] i32
  (return (add.trap a b)))
(defn sub [a i32, b i32] i32
  (return (sub.trap a b)))
";
    let once = fmt(&dir, "defs.lisp", source);
    let expected = "\
;; file header
(ns demo)

;; doc for Point
(loc \"demo.c\" 1 1)
(record Point {:repr :c} [x i32, y i32])

(variant Shape [Circle i32, Rect i32])

;; doc for Color
(enum Color [Red 0, Blue 1])

(loc \"demo.c\" 10 1)
(defn add [a i32, b i32] i32
  (return (add.trap a b)))

(defn sub [a i32, b i32] i32
  (return (sub.trap a b)))
";
    assert_eq!(text(&once), expected);
    assert_eq!(
        crate::reader::forms(source).unwrap(),
        crate::reader::forms(&once).unwrap()
    );
    let twice = fmt(&dir, "defs2.lisp", &once);
    assert_eq!(once, twice);
}

#[test]
fn wraps_over_long_lines_cleanly_without_breaking_literals_or_comments() {
    let dir = scratch("fmt-wrap");
    let source = b"\
(ns wrap)
(record vtable.Widget [destroy (ptr (fn [this (ptr Widget)] void)), draw (ptr (fn [this (ptr Widget), x i32, y i32] void)), resize (ptr (fn [this (ptr Widget), w i32, h i32] void))])
(record Meta {:repr :c, :align 8, :size 64, :packed false, :c/typedef true, :namespace \"very.long.namespace.path\", :doc \"keep this string intact even with spaces and, commas\"} [x i32, y i32])
(defn branch [a i32, b i32, c i32] i32 (if (lt a b) (return (add.trap (add.trap a b) (mul.trap b c))) (return (sub.trap (sub.trap b a) (mul.trap a c)))))
(def keep_char [a \\  b \\( c \\; d \"string with spaces that must never break at all even past ninety-six columns easily\"]) ;; trailing comment past 96 cols
";
    let once = fmt(&dir, "wrap.lisp", source);
    let out = text(&once);
    assert_eq!(
        crate::reader::forms(source).unwrap(),
        crate::reader::forms(&once).unwrap()
    );
    let twice = fmt(&dir, "wrap2.lisp", &once);
    assert_eq!(once, twice, "second run changed:\n{out}");
    assert!(out.lines().count() > 8, "expected wrapping:\n{out}");
    assert!(
        out.contains("\"keep this string intact even with spaces and, commas\""),
        "{out}"
    );
    assert!(
        out.contains(
            "\"string with spaces that must never break at all even past ninety-six columns easily\""
        ),
        "{out}"
    );
    assert!(out.contains("\\ "), "{out}");
    assert!(out.contains(";; trailing comment past 96 cols"), "{out}");
    for line in out.lines() {
        if line.contains("vtable.Widget") || line.contains("destroy") || line.contains("resize") {
            assert!(
                line.len() <= 96,
                "line exceeds 96 cols ({}): {line}",
                line.len()
            );
        }
    }
}

#[test]
fn pretty_flattens_rustc_lets_cleans_begins_and_locs_and_checks_cleanly() {
    let dir = scratch("fmt-pretty-rs");
    let source = b"\
(ns demo {:edition 2024})
(declare calc [x i32] i32)
(loc \"demo.rs\" 1 1)
(loc \"demo.rs\" 1 1)
(defn calc [x i32] i32
  (loc \"demo.rs\" 2 5)
  (loc \"demo.rs\" 2 5)
  (let [a (the i32 (add.trap x 1))]
    (loc \"demo.rs\" 3 5)
    (let [b (the i32 (add.trap a 2))]
      (loc \"demo.rs\" 4 5)
      (let [^:mut c (the i32 (add.trap b 3))]
        (loc \"demo.rs\" 5 5)
        (begin (set! c (add.trap c 1)))
        (loc \"demo.rs\" 6 5)
        c))))
(defn side [p (ptr i32)] unit
  (set! (deref p) 7)
  (begin))
(defn empty [] unit
  (begin))
";
    let once = fmt_pretty(&dir, "rs.lisp", source);
    let out = text(&once);
    assert_eq!(out.matches("(let [").count(), 1, "{out}");
    assert!(out.contains("a (the i32 (add.trap x 1)),"), "{out}");
    assert!(out.contains("b (the i32 (add.trap a 2)),"), "{out}");
    assert!(out.contains("^:mut c (the i32 (add.trap b 3))]"), "{out}");
    assert_eq!(out.matches("(loc \"demo.rs\" 1 1)").count(), 1, "{out}");
    assert_eq!(out.matches("(loc \"demo.rs\" 2 5)").count(), 1, "{out}");
    assert!(!out.contains("(begin (set!"), "{out}");
    assert!(out.contains("(set! c (add.trap c 1))"), "{out}");
    let side_at = out.find("(defn side").unwrap();
    let empty_at = out.find("(defn empty").unwrap();
    assert!(!out[side_at..empty_at].contains("(begin)"), "{out}");
    assert!(out[empty_at..].contains("(begin)"), "{out}");
    let twice = fmt_pretty(&dir, "rs2.lisp", &once);
    assert_eq!(once, twice, "second --pretty run changed:\n{out}");
    let plain = fmt(&dir, "rs3.lisp", &once);
    assert_eq!(once, plain, "plain fmt changed --pretty output:\n{out}");
    std::fs::write(dir.join("checked.lisp"), &once).unwrap();
    crate::tools();
    let chk = crate::run_in(
        &crate::bin().join("cap-lisp"),
        &dir,
        &["check", "checked.lisp"],
        &[],
    );
    assert_eq!(chk.status.code(), Some(0), "{}\n{out}", text(&chk.stderr));
}

#[test]
fn pretty_cleans_flat_cc_output_and_checks_cleanly() {
    let dir = scratch("fmt-pretty-cc");
    let source = b"\
(ns cc_demo {:language :c})
(deftype char u8)
(loc \"demo.c\" 1 1)
(record Big {:repr :c} [a i32, b i32, c i32, d i32, e i32, f i32, g i32, h i32, i i32, j i32, k i32, l i32])
(loc \"demo.c\" 2 1)
(defn c/add [a i32, b i32] i32
(let [^:mut x (add.trap a (the i32 1))]
(let [^:mut y (add.trap x b)]
(if (gt y (the i32 10)) (begin (return (add.trap y a))) (begin (return (sub.trap y b))))
(unreachable))))
";
    let once = fmt_pretty(&dir, "cc.lisp", source);
    let out = text(&once);
    assert_eq!(out.matches("(let [").count(), 1, "{out}");
    assert!(!out.contains("(begin (return"), "{out}");
    assert!(out.contains("\n  (let [^:mut x"), "{out}");
    let twice = fmt_pretty(&dir, "cc2.lisp", &once);
    assert_eq!(once, twice, "second --pretty run changed:\n{out}");
    std::fs::write(dir.join("cc_checked.lisp"), &once).unwrap();
    crate::tools();
    let chk = crate::run_in(
        &crate::bin().join("cap-lisp"),
        &dir,
        &["check", "cc_checked.lisp"],
        &[],
    );
    assert_eq!(chk.status.code(), Some(0), "{}\n{out}", text(&chk.stderr));
}

struct ClojureChecker<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> ClojureChecker<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn is_ws(b: u8) -> bool {
        matches!(b, b' ' | b'\t' | b'\r' | b'\n' | b',')
    }

    fn is_macro_delim(b: u8) -> bool {
        Self::is_ws(b)
            || matches!(
                b,
                b'(' | b')'
                    | b'['
                    | b']'
                    | b'{'
                    | b'}'
                    | b'"'
                    | b';'
                    | b'\''
                    | b'`'
                    | b'~'
                    | b'^'
                    | b'@'
                    | b'\\'
            )
    }

    fn skip_ws_and_comments(&mut self) -> Result<(), String> {
        loop {
            while self.pos < self.bytes.len() && Self::is_ws(self.bytes[self.pos]) {
                self.pos += 1;
            }
            if self.pos >= self.bytes.len() {
                return Ok(());
            }
            if self.bytes[self.pos] == b';' {
                while self.pos < self.bytes.len() && self.bytes[self.pos] != b'\n' {
                    self.pos += 1;
                }
                continue;
            }
            if self.bytes[self.pos] == b'#'
                && self.pos + 1 < self.bytes.len()
                && self.bytes[self.pos + 1] == b'_'
            {
                self.pos += 2;
                self.skip_ws_and_comments()?;
                if self.pos >= self.bytes.len() {
                    return Err("EOF after #_ discard".into());
                }
                self.read_form()?;
                continue;
            }
            return Ok(());
        }
    }

    fn check_all(&mut self) -> Result<usize, String> {
        let mut count = 0;
        loop {
            self.skip_ws_and_comments()?;
            if self.pos >= self.bytes.len() {
                return Ok(count);
            }
            self.read_form()?;
            count += 1;
        }
    }

    fn read_form(&mut self) -> Result<(), String> {
        self.skip_ws_and_comments()?;
        if self.pos >= self.bytes.len() {
            return Err("unexpected EOF".into());
        }
        let b = self.bytes[self.pos];
        match b {
            b'(' | b'[' | b'{' => {
                let close = match b {
                    b'(' => b')',
                    b'[' => b']',
                    _ => b'}',
                };
                self.pos += 1;
                let mut elems = 0usize;
                loop {
                    self.skip_ws_and_comments()?;
                    if self.pos >= self.bytes.len() {
                        return Err(format!("unclosed {}", b as char));
                    }
                    if self.bytes[self.pos] == close {
                        self.pos += 1;
                        break;
                    }
                    if matches!(self.bytes[self.pos], b')' | b']' | b'}') {
                        return Err(format!(
                            "mismatched closing {} at byte {}",
                            self.bytes[self.pos] as char, self.pos
                        ));
                    }
                    self.read_form()?;
                    elems += 1;
                }
                if b == b'{' && !elems.is_multiple_of(2) {
                    return Err(format!("map literal with odd element count {elems}"));
                }
                Ok(())
            }
            b')' | b']' | b'}' => Err(format!("unmatched {} at byte {}", b as char, self.pos)),
            b'"' => self.read_string(),
            b'\\' => self.read_char(),
            b'\'' | b'`' => {
                self.pos += 1;
                self.read_form()
            }
            b'~' => {
                self.pos += 1;
                if self.pos < self.bytes.len() && self.bytes[self.pos] == b'@' {
                    self.pos += 1;
                }
                self.read_form()
            }
            b'^' => {
                self.pos += 1;
                self.read_form()?;
                self.read_form()
            }
            b'#' => self.read_dispatch(),
            _ => self.read_token(),
        }
    }

    fn read_string(&mut self) -> Result<(), String> {
        self.pos += 1;
        while self.pos < self.bytes.len() {
            let c = self.bytes[self.pos];
            self.pos += 1;
            if c == b'"' {
                return Ok(());
            }
            if c == b'\\' {
                if self.pos >= self.bytes.len() {
                    return Err("EOF in string escape".into());
                }
                let e = self.bytes[self.pos];
                self.pos += 1;
                match e {
                    b't' | b'r' | b'n' | b'\\' | b'"' | b'b' | b'f' => {}
                    b'u' => {
                        if self.pos + 4 > self.bytes.len() {
                            return Err("short \\u escape in string".into());
                        }
                        let mut v = 0u32;
                        for k in 0..4 {
                            let d = self.bytes[self.pos + k];
                            let hv = match d {
                                b'0'..=b'9' => (d - b'0') as u32,
                                b'a'..=b'f' => (d - b'a' + 10) as u32,
                                b'A'..=b'F' => (d - b'A' + 10) as u32,
                                _ => {
                                    return Err(format!(
                                        "bad hex in \\u escape at byte {}",
                                        self.pos + k
                                    ));
                                }
                            };
                            v = v * 16 + hv;
                        }
                        if (0xD800..0xE000).contains(&v) {
                            return Err(format!("surrogate \\u{v:04x} in string"));
                        }
                        self.pos += 4;
                    }
                    _ => {
                        return Err(format!(
                            "invalid Clojure string escape \\{} at byte {}",
                            e as char, self.pos
                        ));
                    }
                }
            }
        }
        Err("unclosed string literal".into())
    }

    fn read_char(&mut self) -> Result<(), String> {
        self.pos += 1;
        if self.pos >= self.bytes.len() {
            return Err("EOF after \\ character literal".into());
        }
        let start = self.pos;
        let first = self.bytes[self.pos];
        self.pos += 1;
        if !Self::is_macro_delim(first) {
            while self.pos < self.bytes.len() && !Self::is_macro_delim(self.bytes[self.pos]) {
                self.pos += 1;
            }
        }
        let tok = &self.bytes[start..self.pos];
        if tok.len() == 1 {
            if tok[0] >= 0x80 {
                return Err("non-ASCII single-byte char literal".into());
            }
            return Ok(());
        }
        if matches!(
            tok,
            b"space" | b"newline" | b"tab" | b"return" | b"formfeed" | b"backspace"
        ) {
            return Ok(());
        }
        if tok.len() == 5 && tok[0] == b'u' {
            let mut v = 0u32;
            for &d in &tok[1..] {
                let hv = match d {
                    b'0'..=b'9' => (d - b'0') as u32,
                    b'a'..=b'f' => (d - b'a' + 10) as u32,
                    b'A'..=b'F' => (d - b'A' + 10) as u32,
                    _ => {
                        return Err(format!(
                            "bad \\u char literal \\{}",
                            String::from_utf8_lossy(tok)
                        ));
                    }
                };
                v = v * 16 + hv;
            }
            if (0xD800..0xE000).contains(&v) {
                return Err(format!("surrogate char \\u{v:04x}"));
            }
            return Ok(());
        }
        Err(format!(
            "unsupported Clojure character literal \\{}",
            String::from_utf8_lossy(tok)
        ))
    }

    fn read_dispatch(&mut self) -> Result<(), String> {
        self.pos += 1;
        if self.pos >= self.bytes.len() {
            return Err("EOF after #".into());
        }
        let next = self.bytes[self.pos];
        if matches!(next, b'|' | b';' | b'\\') {
            return Err(format!(
                "non-Clojure dispatch #{} at byte {}",
                next as char, self.pos
            ));
        }
        if next == b'_' {
            self.pos += 1;
            self.read_form()?;
            return self.read_form();
        }
        if !next.is_ascii_alphabetic() {
            return Err(format!(
                "unsupported Clojure dispatch #{} at byte {}",
                next as char, self.pos
            ));
        }
        let start = self.pos;
        while self.pos < self.bytes.len() && !Self::is_macro_delim(self.bytes[self.pos]) {
            self.pos += 1;
        }
        let tag = &self.bytes[start..self.pos];
        if matches!(tag, b"t" | b"f" | b"true" | b"false")
            || (tag.len() >= 2
                && matches!(tag[0], b'x' | b'b' | b'o' | b'd')
                && tag[1..]
                    .iter()
                    .all(|c| c.is_ascii_hexdigit() || *c == b'-' || *c == b'+'))
        {
            return Err(format!(
                "non-Clojure #{} literal at byte {}",
                String::from_utf8_lossy(tag),
                start
            ));
        }
        if self.pos < self.bytes.len() && self.bytes[self.pos] == b'(' {
            return Err(format!(
                "tagged literal #{} cannot attach directly to `(`",
                String::from_utf8_lossy(tag)
            ));
        }
        self.read_form()
    }

    fn read_token(&mut self) -> Result<(), String> {
        let start = self.pos;
        while self.pos < self.bytes.len() && !Self::is_macro_delim(self.bytes[self.pos]) {
            self.pos += 1;
        }
        let tok = &self.bytes[start..self.pos];
        if tok.is_empty() {
            return Err(format!("empty token at byte {start}"));
        }
        let s = std::str::from_utf8(tok).map_err(|_| format!("bad UTF-8 token at {start}"))?;
        let starts_num = tok[0].is_ascii_digit()
            || (tok.len() >= 2 && matches!(tok[0], b'+' | b'-') && tok[1].is_ascii_digit());
        if starts_num {
            return Self::validate_clojure_number(s);
        }
        if let Some(rest) = s.strip_prefix(':') {
            if rest.is_empty() || rest.starts_with(':') || rest.ends_with('/') {
                return Err(format!("invalid Clojure keyword {s:?}"));
            }
            if rest.matches('/').count() > 1 {
                return Err(format!("invalid multi-slash keyword {s:?}"));
            }
            return Ok(());
        }
        if s != "/" && (s.matches('/').count() > 1 || s.ends_with('/')) {
            return Err(format!("invalid Clojure symbol {s:?}"));
        }
        Ok(())
    }

    fn validate_clojure_number(s: &str) -> Result<(), String> {
        let (neg, unsigned) = if let Some(r) = s.strip_prefix('-') {
            (true, r)
        } else if let Some(r) = s.strip_prefix('+') {
            (false, r)
        } else {
            (false, s)
        };
        let (bigint, core) = if let Some(r) = unsigned.strip_suffix('N') {
            (true, r)
        } else {
            (false, unsigned)
        };
        if let Some(hex) = core.strip_prefix("0x").or_else(|| core.strip_prefix("0X")) {
            if hex.is_empty() || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(format!("invalid Clojure hex integer {s:?}"));
            }
            let val =
                u128::from_str_radix(hex, 16).map_err(|_| format!("hex integer overflow {s:?}"))?;
            if !bigint && !Self::fits_i64(neg, val) {
                return Err(format!("Clojure integer exceeds Long without N: {s:?}"));
            }
            return Ok(());
        }
        if let Some(rpos) = core.find(['r', 'R']) {
            let rstr = &core[..rpos];
            let digits = &core[rpos + 1..];
            let radix: u32 = rstr
                .parse()
                .map_err(|_| format!("invalid Clojure radix in {s:?}"))?;
            if !(2..=36).contains(&radix) || digits.is_empty() {
                return Err(format!("invalid Clojure radix integer {s:?}"));
            }
            let val = u128::from_str_radix(digits, radix)
                .map_err(|_| format!("invalid Clojure radix digits in {s:?}"))?;
            if !bigint && !Self::fits_i64(neg, val) {
                return Err(format!(
                    "Clojure radix integer exceeds Long without N: {s:?}"
                ));
            }
            return Ok(());
        }
        if !core.is_empty() && core.bytes().all(|b| b.is_ascii_digit()) {
            if core.len() > 1 && core.starts_with('0') {
                return Err(format!("leading-zero integer in Clojure: {s:?}"));
            }
            let val: u128 = core
                .parse()
                .map_err(|_| format!("integer overflow {s:?}"))?;
            if !bigint && !Self::fits_i64(neg, val) {
                return Err(format!("Clojure integer exceeds Long without N: {s:?}"));
            }
            return Ok(());
        }
        if bigint {
            return Err(format!("invalid Clojure number {s:?}"));
        }
        let fcore = unsigned.strip_suffix('M').unwrap_or(unsigned);
        let bytes = fcore.as_bytes();
        let mut i = 0;
        let d0 = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i == d0 {
            return Err(format!("invalid Clojure number {s:?}"));
        }
        let mut has_float_part = false;
        if i < bytes.len() && bytes[i] == b'.' {
            has_float_part = true;
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
        }
        if i < bytes.len() && matches!(bytes[i], b'e' | b'E') {
            has_float_part = true;
            i += 1;
            if i < bytes.len() && matches!(bytes[i], b'+' | b'-') {
                i += 1;
            }
            let e0 = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            if i == e0 {
                return Err(format!("invalid Clojure float exponent {s:?}"));
            }
        }
        if i == bytes.len() && (has_float_part || unsigned.ends_with('M')) {
            return Ok(());
        }
        Err(format!("invalid Clojure number token {s:?}"))
    }

    fn fits_i64(neg: bool, val: u128) -> bool {
        if neg {
            val <= (i64::MAX as u128) + 1
        } else {
            val <= i64::MAX as u128
        }
    }
}

fn assert_strict_clojure_valid(bytes: &[u8], label: &str) {
    let mut checker = ClojureChecker::new(bytes);
    if let Err(e) = checker.check_all() {
        panic!(
            "{label} is not strict Clojure valid: {e}\n---\n{}",
            String::from_utf8_lossy(bytes)
        );
    }
}

fn fmt_clojure(dir: &Path, name: &str, source: &[u8]) -> Vec<u8> {
    std::fs::write(dir.join(name), source).unwrap();
    let r = cap(dir, &["fmt", "--clojure", name]);
    assert_eq!(r.status.code(), Some(0), "{}", text(&r.stderr));
    r.stdout
}

#[test]
fn fmt_help_fits_terminal_bounds() {
    let dir = scratch("fmt-help");
    let r = cap(&dir, &["fmt", "--help"]);
    assert_eq!(r.status.code(), Some(0), "{}", text(&r.stderr));
    let out = text(&r.stdout);
    let lines: Vec<&str> = out.lines().collect();
    assert!(
        lines.len() <= 28,
        "cap fmt --help has {} lines (> 28):\n{out}",
        lines.len()
    );
    for (i, line) in lines.iter().enumerate() {
        assert!(
            line.len() <= 80,
            "cap fmt --help line {} is {} cols (> 80): {line}",
            i + 1,
            line.len()
        );
    }
    assert!(out.contains("--clojure"), "{out}");
}

#[test]
fn clojure_mode_converts_all_lexical_forms_and_combines_with_pretty() {
    let dir = scratch("fmt-clojure-forms");
    let source = b"\
#| top block
   comment |#
(ns clj_test)
(defn demo [x u32] u64
  (let [a 0u32]
    (let [b -5i32]
      (let [c 18446744073709551615u64,
            d 2.5f64,
            h #x1f,
            hb #x8000000000000000,
            bn #b-101,
            oc #o17,
            ch1 #\\a,
            ch2 #\\x9,
            ch3 #\\null,
            ch4 #\\ ,
            s \"bell\\a esc\\x1b; ok\\n\"]
        #;(ignored 1 2)
        (begin (add.wrap c hb))))))
";
    let once = fmt_clojure(&dir, "clj.lisp", source);
    let out = text(&once);
    assert_strict_clojure_valid(&once, "clj.lisp");
    assert!(out.contains("#u32 0"), "{out}");
    assert!(out.contains("#i32 -5"), "{out}");
    assert!(out.contains("#u64 18446744073709551615N"), "{out}");
    assert!(out.contains("#f64 2.5"), "{out}");
    assert!(out.contains("0x1f"), "{out}");
    assert!(out.contains("0x8000000000000000N"), "{out}");
    assert!(out.contains("-2r101"), "{out}");
    assert!(out.contains("8r17"), "{out}");
    assert!(out.contains("\\a"), "{out}");
    assert!(out.contains("\\u0009"), "{out}");
    assert!(out.contains("\\u0000"), "{out}");
    assert!(out.contains("\\space"), "{out}");
    assert!(out.contains("\"bell\\u0007 esc\\u001b ok\\n\""), "{out}");
    assert!(out.contains("#_(ignored 1 2)"), "{out}");
    assert!(!out.contains("#|"), "{out}");
    assert!(!out.contains("#;"), "{out}");

    assert!(crate::reader::semantic_forms(source).is_err());
    assert!(crate::reader::semantic_forms(&once).is_ok());
    let twice = fmt_clojure(&dir, "clj2.lisp", &once);
    assert_eq!(once, twice, "second --clojure run changed:\n{out}");
    assert_eq!(
        crate::reader::semantic_forms(&once).unwrap(),
        crate::reader::semantic_forms(&twice).unwrap()
    );

    std::fs::write(dir.join("cp.lisp"), source).unwrap();
    let r = cap(&dir, &["fmt", "--clojure", "--pretty", "cp.lisp"]);
    assert_eq!(r.status.code(), Some(0), "{}", text(&r.stderr));
    let cp_out = text(&r.stdout);
    assert_strict_clojure_valid(&r.stdout, "cp.lisp");
    assert_eq!(cp_out.matches("(let [").count(), 1, "{cp_out}");
    assert!(!cp_out.contains("(begin (add.wrap"), "{cp_out}");
    std::fs::write(dir.join("cp2.lisp"), &r.stdout).unwrap();
    let r2 = cap(&dir, &["fmt", "--clojure", "--pretty", "cp2.lisp"]);
    assert_eq!(r2.status.code(), Some(0), "{}", text(&r2.stderr));
    assert_eq!(r.stdout, r2.stdout, "second --clojure --pretty run changed");
}

#[test]
fn clojure_mode_entire_corpus_is_strict_clojure_idempotent_and_ast_exact() {
    let dir = scratch("fmt-clojure-corpus");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    let mut folders = vec![root.join("tables"), root.join("tests/cap-lisp/data")];
    while let Some(folder) = folders.pop() {
        for e in std::fs::read_dir(&folder).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                folders.push(p);
            } else if p.extension().is_some_and(|x| x == "lisp") {
                files.push(p);
            }
        }
    }
    files.sort();
    assert!(files.len() > 100, "{}", files.len());
    let mut compared = 0;
    for (k, p) in files.iter().enumerate() {
        let source = std::fs::read(p).unwrap();
        let Ok(before) = crate::reader::semantic_forms(&source) else {
            continue;
        };
        let once = fmt_clojure(&dir, &format!("{k}.lisp"), &source);
        assert_strict_clojure_valid(&once, &p.display().to_string());
        let after = crate::reader::semantic_forms(&once).unwrap_or_else(|e| panic!("{p:?}: {e}"));
        assert_eq!(before, after, "{p:?}: semantic AST changed");
        let twice = fmt_clojure(&dir, &format!("{k}.again.lisp"), &once);
        assert_eq!(once, twice, "{p:?}: second --clojure run changed it");
        compared += 1;
    }
    assert!(compared > 100, "only {compared} files compared");
}

#[test]
fn build_persisted_cap_lisp_passes_strict_clojure_reader() {
    let dir = scratch("fmt-build-clojure");
    crate::mixed(&dir);
    let r = cap(
        &dir,
        &[
            "build", "main.c", "util.rs", "--target", "rv64imac", "--abi", "lp64", "-o", "prog",
        ],
    );
    assert_eq!(r.status.code(), Some(0), "{}", text(&r.stderr));
    for name in ["prog.1.cap.lisp", "prog.2.cap.lisp"] {
        let path = dir.join(".cap-build").join(name);
        let bytes = std::fs::read(&path).unwrap();
        assert_strict_clojure_valid(&bytes, name);
        assert!(
            crate::reader::forms(&bytes).is_ok(),
            "{name} must read back cleanly with cap-common"
        );
    }
}
