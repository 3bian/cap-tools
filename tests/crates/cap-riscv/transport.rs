// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_riscv::cli::ExitStatus;
use cap_riscv::transport::address::TransportAddress;
use cap_riscv::transport::base64;
use cap_riscv::transport::web_socket;

#[test]
fn the_vectors_of_rfc_4648() {
    let cases: [(&[u8], &[u8]); 7] = [
        (b"", b""),
        (b"f", b"Zg=="),
        (b"fo", b"Zm8="),
        (b"foo", b"Zm9v"),
        (b"foob", b"Zm9vYg=="),
        (b"fooba", b"Zm9vYmE="),
        (b"foobar", b"Zm9vYmFy"),
    ];
    for (plain, encoded) in cases {
        let mut text = [0u8; 16];
        assert_eq!(base64::encoded_length(plain.len()), encoded.len());
        let length = base64::encode(plain, &mut text);
        assert_eq!(&text[..length], encoded);
        let mut bytes = [0u8; 16];
        let length = base64::decode(encoded, &mut bytes)
            .ok()
            .expect("it decodes");
        assert_eq!(&bytes[..length], plain);
    }
    let mut bytes = [0u8; 16];
    assert!(base64::decode(b"Zm9v!", &mut bytes).is_err());
}

#[test]
fn the_accept_key_of_rfc_6455() {
    let mut key = [0u8; 28];
    web_socket::accept_key(b"dGhlIHNhbXBsZSBub25jZQ==", &mut key);
    assert_eq!(&key, b"s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
}

#[test]
fn the_host_transports_are_refused_naming_the_others() {
    let cases: [&[u8]; 4] = [
        b"gpio-chip:/dev/gpiochip0",
        b"i2c-bus:/dev/i2c-1",
        b"spi-device:/dev/spidev0.0",
        b"tap:tap0",
    ];
    for text in cases {
        let error = TransportAddress::parse(text).err().expect("it is refused");
        assert!(
            error.status == ExitStatus::Refused,
            "{}",
            String::from_utf8_lossy(text)
        );
        let help =
            String::from_utf8_lossy(error.help().expect("it lists the transports")).into_owned();
        assert!(
            help.contains("`tcp:`") && help.contains("`program:`"),
            "{help}"
        );
    }
}

#[test]
fn addresses_keep_their_text() {
    let address = TransportAddress::parse(b"tcp:localhost:1234")
        .ok()
        .expect("it parses");
    assert!(!address.text().is_empty());
    assert!(TransportAddress::parse(b"stdio").is_ok());
}

#[test]
fn raw_tty_normalizes_bare_lf_without_doubling_crlf() {
    let mut out = [0u8; 64];
    let mut last_cr = false;

    let n = cap_riscv::transport::normalize_raw_tty_newlines(
        b"Booting Linux\nNext\n",
        &mut out,
        &mut last_cr,
    );
    assert_eq!(&out[..n], b"Booting Linux\r\nNext\r\n");

    let n = cap_riscv::transport::normalize_raw_tty_newlines(
        b"CheriBSD\r\nPrompt# ",
        &mut out,
        &mut last_cr,
    );
    assert_eq!(&out[..n], b"CheriBSD\r\nPrompt# ");

    let n1 = cap_riscv::transport::normalize_raw_tty_newlines(b"split\r", &mut out, &mut last_cr);
    assert_eq!(&out[..n1], b"split\r");
    let n2 = cap_riscv::transport::normalize_raw_tty_newlines(b"\nnext\n", &mut out, &mut last_cr);
    assert_eq!(&out[..n2], b"\nnext\r\n");
}

#[test]
fn raw_tty_console_escape_ctrl_a_x_quits_and_ctrl_a_ctrl_a_passes_literal() {
    let mut out = [0u8; 64];
    let mut pending = false;

    // Plain input passes through unchanged.
    let (n, quit) = cap_riscv::transport::filter_raw_tty_escape(b"ls -la\n", &mut out, &mut pending);
    assert_eq!(&out[..n], b"ls -la\n");
    assert!(!quit);
    assert!(!pending);

    // Ctrl-A Ctrl-A forwards a single literal Ctrl-A (0x01).
    let (n, quit) = cap_riscv::transport::filter_raw_tty_escape(b"\x01\x01abc", &mut out, &mut pending);
    assert_eq!(&out[..n], b"\x01abc");
    assert!(!quit);
    assert!(!pending);

    // Ctrl-A followed by non-x forwards both bytes untouched.
    let (n, quit) = cap_riscv::transport::filter_raw_tty_escape(b"\x01e", &mut out, &mut pending);
    assert_eq!(&out[..n], b"\x01e");
    assert!(!quit);
    assert!(!pending);

    // Ctrl-A x in a single chunk quits immediately.
    let (n, quit) = cap_riscv::transport::filter_raw_tty_escape(b"hi\x01xignored", &mut out, &mut pending);
    assert_eq!(&out[..n], b"hi");
    assert!(quit);
    assert!(!pending);

    // Split across two reads: Ctrl-A then uppercase X.
    let (n1, q1) = cap_riscv::transport::filter_raw_tty_escape(b"\x01", &mut out, &mut pending);
    assert_eq!(n1, 0);
    assert!(!q1);
    assert!(pending);
    let (n2, q2) = cap_riscv::transport::filter_raw_tty_escape(b"X", &mut out, &mut pending);
    assert_eq!(n2, 0);
    assert!(q2);
    assert!(!pending);

    // Ctrl-A followed by Ctrl-X (0x18, holding Ctrl down) also quits.
    let (n3, q3) = cap_riscv::transport::filter_raw_tty_escape(b"\x01\x18", &mut out, &mut pending);
    assert_eq!(n3, 0);
    assert!(q3);
    assert!(!pending);
}
