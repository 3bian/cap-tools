// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_riscv::duration;
use cap_riscv::size;

fn bytes(text: &[u8]) -> Option<u64> {
    size::parse(text).ok()
}

fn nanoseconds(text: &[u8]) -> Option<u64> {
    duration::parse(text).ok()
}

#[test]
fn sizes_take_binary_units() {
    assert_eq!(bytes(b"4096"), Some(4096));
    assert_eq!(bytes(b"512MiB"), Some(512 << 20));
    assert_eq!(bytes(b"1 GiB"), Some(1 << 30));
    assert_eq!(bytes(b"1.5KiB"), Some(1536));
    assert_eq!(bytes(b"2g"), Some(2 << 30));
    assert_eq!(bytes(b"128MiB"), Some(128 << 20));
    assert_eq!(bytes(b"0.5B"), Some(1));
    assert_eq!(bytes(b"1MB"), None);
    assert_eq!(bytes(b"MiB"), None);
    assert_eq!(bytes(b"1 parsec"), None);
    assert_eq!(bytes(b"99999999999TiB"), None);
    assert_eq!(bytes(b"1.2.3KiB"), None);
    assert_eq!(bytes(b"."), None);
}

#[test]
fn size_refusals_give_their_reason() {
    let Err(error) = size::parse(b"1MB") else {
        panic!("refused");
    };
    assert_eq!(
        error.text(),
        b"`MB` is ambiguous; use binary units: B, KiB, MiB, GiB or TiB"
    );
    let Err(error) = size::parse(b"MiB") else {
        panic!("refused");
    };
    assert_eq!(
        error.text(),
        b"`MiB` is not a size; write a number and a unit, such as `512MiB`"
    );
    let Err(error) = size::parse(b"99999999999TiB") else {
        panic!("refused");
    };
    assert_eq!(error.text(), b"`99999999999TiB` is too large");
}

#[test]
fn every_duration_unit_is_read() {
    assert_eq!(nanoseconds(b"2"), Some(2_000_000_000));
    assert_eq!(nanoseconds(b"500ms"), Some(500_000_000));
    assert_eq!(nanoseconds(b"1.5s"), Some(1_500_000_000));
    assert_eq!(nanoseconds(b"2m"), Some(120_000_000_000));
    assert_eq!(nanoseconds(b"1h"), Some(3_600_000_000_000));
    assert_eq!(nanoseconds(b"0.1ms"), Some(100_000));
}

#[test]
fn other_durations_are_refused() {
    assert_eq!(nanoseconds(b""), None);
    assert_eq!(nanoseconds(b"fast"), None);
    assert_eq!(nanoseconds(b"2d"), None);
    assert_eq!(nanoseconds(b"1e400s"), None);
    assert_eq!(nanoseconds(b"99999999999h"), None);
    let Err(error) = duration::parse(b"fast") else {
        panic!("refused");
    };
    assert_eq!(
        error.text(),
        b"`fast` is not a duration; write a number and a unit, such as `500ms`, `2s`, `1m` or `1h`"
    );
}
