// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{infer, module, scratch_dir, write};
use cap_common::report::format::Format;
use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_infer::options::{Options, Path as OptionPath};
use cap_infer::pass::Infer;

#[test]
fn uninit_is_a_value_not_a_call() {
    let r = infer(
        "uninit",
        &module(
            "(defn f [] u8\n\
             (let [^:mut b (the (array u8 4) (uninit (array u8 4)))]\n\
             (set! (index b 3) (the u8 1))\n\
             (index b 3)))",
        ),
        &[],
    );
    assert_eq!(r.status, 0, "{}", r.report);
    assert_eq!(r.proven, 1, "{}", r.report);
    let r = infer(
        "uninit-past",
        &module(
            "(defn f [] u8\n\
             (let [^:mut b (the (array u8 4) (uninit (array u8 4)))]\n\
             (index b 4)))",
        ),
        &[],
    );
    assert_eq!(r.count("X002"), 1, "{}", r.report);
}

#[test]
fn an_open_source_is_read_and_left_open() {
    let dir = scratch_dir("open-source");
    let input = write(
        &dir,
        "real.lisp",
        &module("(defn f [p (ptr u8)] u8 (index p 1))"),
    );
    let thread = std::thread::Builder::new()
        .stack_size(8 << 20)
        .spawn(move || {
            let mut system = System::new();
            let mut options = Options::new();
            options.format = Format::Lisp;
            options.strict_safety = true;
            options.directory = OptionPath::from(dir.to_str().unwrap().as_bytes()).unwrap();
            let file = system
                .open(input.to_str().unwrap().as_bytes(), Access::Read)
                .ok()
                .unwrap();
            options.source = Some(file);
            let out_path = dir.join("out.lisp");
            let report_path = dir.join("report.lisp");
            let out = system
                .open(out_path.to_str().unwrap().as_bytes(), Access::Write)
                .ok()
                .unwrap();
            let report = system
                .open(report_path.to_str().unwrap().as_bytes(), Access::Write)
                .ok()
                .unwrap();
            let mut infer = Infer::new(&mut system, &options).ok().unwrap();
            let outcome = infer.run(&mut system, &options, b"shown-name.lisp", out, report);
            infer.finish(&mut system);
            assert!(system.seek(file, 0).is_ok());
            let mut b = [0u8; 7];
            assert_eq!(system.read(file, &mut b).ok(), Some(7));
            assert_eq!(&b[..3], b"(ns");
            system.close(file);
            system.close(out);
            system.close(report);
            (
                outcome.status,
                std::fs::read_to_string(&report_path).unwrap(),
                std::fs::read_to_string(&out_path).unwrap(),
            )
        });
    let (status, report, output) = thread.unwrap().join().unwrap();
    assert_eq!(status, 1, "{report}");
    assert!(report.contains("shown-name.lisp"), "{report}");
    assert!(output.contains("(defn f"), "{output}");
}

#[test]
fn zero_terminated_needs_a_size() {
    let externs = "(extern strlen {:abi :c, :zero-terminated [s], :retains :none} [s (ptr u8)] usize)\n\
                   (extern strnlen {:abi :c, :zero-terminated [s], :nullable [s], :reads [s (bytes n)], :retains :none} [s (ptr u8), n usize] usize)\n";
    let r = infer(
        "zero-terminated",
        &module(&format!(
            "{externs}(defn f [] usize\n\
             (let [^:mut b (the (array u8 4) (make (array u8 4) 97 98 99 0))]\n\
             (strlen (addr-of (index b 0)))))"
        )),
        &["--strict-safety"],
    );
    assert_eq!(r.count("X004"), 1, "{}", r.report);
    assert_eq!(
        r.with_reason("X004", "missing-bound").len(),
        1,
        "{}",
        r.report
    );
    let r = infer(
        "zero-terminated-sized",
        &module(&format!(
            "{externs}(defn f [] usize\n\
             (let [^:mut b (the (array u8 4) (make (array u8 4) 97 98 99 0))]\n\
             (strnlen (addr-of (index b 0)) 4)))"
        )),
        &[],
    );
    assert_eq!(r.status, 0, "{}", r.report);
    assert_eq!(r.proven, 1, "{}", r.report);
}

#[test]
fn an_element_address_in_a_bounded_loop_is_counted() {
    let program = |bound: i32| {
        format!(
            "(record struct.pt {{:repr :c}} [x i64])\n\
             (defn rd [p (ptr struct.pt) {{:counted-by 1}}] i64\n\
             (return (field (deref p) x)))\n\
             (defn run [] i64\n\
             (let [^:mut ps (the (array struct.pt 4) (make (array struct.pt 4) (make struct.pt {{:x (the i64 0)}}) (make struct.pt {{:x (the i64 0)}}) (make struct.pt {{:x (the i64 0)}}) (make struct.pt {{:x (the i64 0)}})))]\n\
             (let [^:mut t (the i64 0)]\n\
             (let [^:mut i (the i32 0)] (while (lt i (the i32 {bound})) (begin\n\
             (set! t (add.trap t (rd (addr-of (index ps i)))))) (set! i (add.trap i (the i32 1)))))\n\
             (return t))))"
        )
    };
    let r = infer("element-address", &module(&program(4)), &[]);
    assert_eq!(r.status, 0, "{}", r.report);
    assert_eq!(r.proven, 2, "{}", r.report);
    let r = infer(
        "element-address-past",
        &module(&program(5)),
        &["--strict-safety"],
    );
    assert_eq!(r.count("X004"), 1, "{}", r.report);
}

#[test]
fn a_pointer_moves_back_only_as_far_as_its_object_starts() {
    let local = |at: i32, back: i32, read: i32| {
        format!(
            "(defn run [] i32\n\
             (let [^:mut w (the (array i32 6) (make (array i32 6)))]\n\
             (let [^:mut p (the (ptr i32) (addr-of (index w (the i32 {at}))))]\n\
             (set! p (addr-of (index p (the isize {back}))))\n\
             (return (add.trap (deref p) (index p (the isize {read})))))))"
        )
    };
    let r = infer("back-inside", &module(&local(5, -2, -3)), &[]);
    assert_eq!(r.status, 0, "{}", r.report);
    assert_eq!(r.proven, 1, "{}", r.report);
    let r = infer("back-to-start", &module(&local(2, -2, 5)), &[]);
    assert_eq!(r.status, 0, "{}", r.report);
    let r = infer("back-below", &module(&local(1, -2, 1)), &[]);
    assert!(r.count("X002") >= 1, "{}", r.report);
    assert!(
        r.report
            .contains("index -2 of `p` is 1 element before the start of its object"),
        "{}",
        r.report
    );
    let r = infer("read-below", &module(&local(3, -1, -3)), &[]);
    assert_eq!(r.count("X002"), 1, "{}", r.report);
    let r = infer(
        "back-from-parameter",
        &module(
            "(defn run [q (ptr i32) {:counted-by 4}] i32\n\
             (return (index q (the isize -1))))",
        ),
        &["--strict-safety"],
    );
    assert_eq!(r.count("X002"), 0, "{}", r.report);
    assert_eq!(r.count("X004"), 1, "{}", r.report);
    assert!(
        r.report
            .contains("an index of `q` is not shown to be inside it"),
        "{}",
        r.report
    );
}
