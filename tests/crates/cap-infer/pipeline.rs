// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;

use crate::{infer, infer_in, module, scratch_dir, write};

#[test]
fn standalone_filter_handles_hand_written_cap_lisp() {
    let src = module(
        "(defn read_one [p (ptr u32) {:counted-by 1}] u32 (deref p))
(defn buf_work [n usize] unit
  (let [p (the (ptr u8) (c/malloc n))]
    (let [^:mut i (the usize 0)]
      (while (lt i n)
        (set! (index p i) (the u8 7))
        (set! i (add.trap i 1))))
    (c/free p)))
(defn caller [] u32
  (let [^:mut x (the u32 42)]
    (buf_work (the usize 16))
    (read_one (addr-of x))))
",
    );
    let r = infer("p-hand", &src, &[]);
    assert_eq!(r.status, 0, "{}", r.report);
    assert_eq!(r.functions, 3, "{}", r.report);
    assert_eq!(r.proven, 3, "{}", r.report);
    assert!(
        r.output.contains("[p (lease read u32) {:counted-by 1}]"),
        "{}",
        r.output
    );
    assert!(r.output.contains("(read_one (borrow x))"), "{}", r.output);
    assert!(
        r.output.contains("(the (own (slice-mut u8))"),
        "{}",
        r.output
    );
    assert!(r.output.contains("(drop p)"), "{}", r.output);
    assert!(r.facts.contains("(facts verdict ["), "{}", r.facts);
}

#[test]
fn standalone_cli_entry_point_filters_file_and_writes_facts() {
    let dir = scratch_dir("p-cli");
    let input = write(
        &dir,
        "in.lisp",
        &module(
            "(defn f [p (ptr u8), n usize] unit
  (let [^:mut i (the usize 0)]
    (while (lt i n)
      (set! (index p i) (the u8 0))
      (set! i (add.trap i 1)))))
",
        ),
    );
    let out = dir.join("out.lisp");
    let facts = dir.join("out.facts");
    let input_s = input.to_str().unwrap().to_string();
    let out_s = out.to_str().unwrap().to_string();
    let facts_s = facts.to_str().unwrap().to_string();
    let dir_s = dir.to_str().unwrap().to_string();

    let status = std::thread::Builder::new()
        .stack_size(8 << 20)
        .spawn(move || {
            let mut system = System::new();
            let args: [&[u8]; 10] = [
                b"cap-infer",
                b"--temp-dir",
                dir_s.as_bytes(),
                b"--target",
                b"rv64imacy",
                b"--facts",
                facts_s.as_bytes(),
                b"-o",
                out_s.as_bytes(),
                input_s.as_bytes(),
            ];
            system.set_arguments(&args);
            let s = cap_infer::program::run(&mut system);
            system.clear_arguments();
            s
        })
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(status, 0);
    let written = std::fs::read_to_string(&out).unwrap();
    assert!(written.contains("(unsafe {:ignore :spatial"), "{written}");
    let fact_text = std::fs::read_to_string(&facts).unwrap();
    assert!(fact_text.contains("hardware-y"), "{fact_text}");

    let input_s = input.to_str().unwrap().to_string();
    let out_s = out.to_str().unwrap().to_string();
    let dir_s = dir.to_str().unwrap().to_string();
    let strict_status = std::thread::Builder::new()
        .stack_size(8 << 20)
        .spawn(move || {
            let mut system = System::new();
            let args: [&[u8]; 9] = [
                b"cap-infer",
                b"--temp-dir",
                dir_s.as_bytes(),
                b"--target",
                b"rv64imacy",
                b"--strict-safety",
                b"-o",
                out_s.as_bytes(),
                input_s.as_bytes(),
            ];
            system.set_arguments(&args);
            let s = cap_infer::program::run(&mut system);
            system.clear_arguments();
            s
        })
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(strict_status, 1);
}

#[test]
fn leasing_and_settle_scale_past_256_functions() {
    let mut forms = String::new();
    forms.push_str("(declare f319 [p (ptr i32) {:counted-by 1}] i32)\n");
    forms.push_str("(defn f0 [] i32 (let [^:mut x (the i32 5)] (f319 (addr-of x))))\n");
    for i in 1..320 {
        forms.push_str(&format!(
            "(defn f{i} [p (ptr i32) {{:counted-by 1}}] i32 (deref p))\n"
        ));
    }
    let r = infer("p-scale-fns", &module(&forms), &[]);
    assert_eq!(r.status, 0, "{}", r.report);
    assert_eq!(r.functions, 320, "{}", r.report);
    assert_eq!(r.proven, 320, "{}", r.report);
    assert!(
        r.output
            .contains("(defn f319 [p (lease read i32) {:counted-by 1}]"),
        "f319 should be leased beyond old 256 cap"
    );
    assert!(
        r.output.contains("(f319 (borrow x))"),
        "caller of f319 should borrow"
    );
}

#[test]
fn more_than_eight_contract_files_accepted() {
    let dir = scratch_dir("p-contracts-12");
    let mut flag_strings: Vec<String> = Vec::new();
    for i in 0..12 {
        let p = write(
            &dir,
            &format!("c{i}.sig"),
            &format!("(extern ext_{i} {{:abi :c, :retains :none}} [p (ptr u8)] unit)\n"),
        );
        flag_strings.push(String::from("--contracts"));
        flag_strings.push(p.to_str().unwrap().to_string());
    }
    let flags: Vec<&str> = flag_strings.iter().map(|s| s.as_str()).collect();
    let src = module(
        "(defn f [] unit
  (let [p (the (ptr u8) (c/malloc (the usize 4)))]
    (ext_11 p)
    (c/free p)))
",
    );
    let r = infer_in(&dir, "main.lisp", &src, &flags);
    assert_eq!(r.status, 0, "{}", r.report);
    assert_eq!(r.proven, 1, "{}", r.report);
}
