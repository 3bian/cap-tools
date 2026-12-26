// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_riscv::bridge::BridgeKind;
use cap_riscv::bridge::Command;
use cap_riscv::bridge::I2cRequest;
use cap_riscv::bridge::Options;
use cap_riscv::bridge::SET_SCRIPT;
use cap_riscv::bridge::SpiBurst;
use cap_riscv::bridge::SpiStep;
use cap_riscv::bridge::WATCH_SCRIPT;
use cap_riscv::bridge::answer;
use cap_riscv::bridge::gpio_get_command;
use cap_riscv::bridge::gpio_in;
use cap_riscv::bridge::gpio_levels_line;
use cap_riscv::bridge::gpio_out;
use cap_riscv::bridge::gpio_set_command;
use cap_riscv::bridge::gpio_watch_command;
use cap_riscv::bridge::i2c_command;
use cap_riscv::bridge::i2c_target;
use cap_riscv::bridge::parse_gpioget;
use cap_riscv::bridge::parse_gpiomon_line;
use cap_riscv::bridge::parse_i2ctransfer;
use cap_riscv::bridge::spi_block;
use cap_riscv::bridge::spi_pipe_command;
use cap_riscv::cli::ExitStatus;
use cap_riscv::error::Phrase;
use cap_riscv::protocol::message::Messages;
use cap_riscv::protocol::message::Stamp;
use cap_riscv::protocol::stream::Line;
use cap_riscv::protocol::stream::encode;

fn options(arguments: &[&str]) -> Options {
    let list: Vec<&[u8]> = arguments.iter().map(|a| a.as_bytes()).collect();
    Options::parse(&list).ok().expect("options are taken")
}

fn refusal(arguments: &[&str]) -> (String, String) {
    let list: Vec<&[u8]> = arguments.iter().map(|a| a.as_bytes()).collect();
    let Err(error) = Options::parse(&list) else {
        panic!("options are refused");
    };
    assert!(error.status == ExitStatus::Refused);
    (
        String::from_utf8_lossy(error.text()).into_owned(),
        String::from_utf8_lossy(error.help().unwrap_or(b"")).into_owned(),
    )
}

fn ring() -> Messages {
    Messages::create().ok().expect("a ring")
}

fn line_of(messages: &Messages, slot: u16) -> String {
    let mut line = Line::create().ok().expect("a line");
    encode(messages, slot, &mut line);
    let mut bytes = vec![0u8; line.length()];
    line.read(0, &mut bytes);
    line.release();
    String::from_utf8(bytes).expect("text")
}

fn words(command: &Command) -> Vec<String> {
    (0..command.count())
        .map(|i| String::from_utf8_lossy(command.get(i)).into_owned())
        .collect()
}

#[test]
fn gpio_options_map_pins_both_ways() {
    let o = options(&[
        "gpio",
        "gpiochip0",
        "--out",
        "0=17",
        "--in=1=27",
        "--bias",
        "pull-up",
        "--channel",
        "gpio0",
    ]);
    assert!(o.kind == BridgeKind::Gpio);
    assert_eq!(o.host.bytes(), b"gpiochip0");
    assert_eq!(o.channel.bytes(), b"gpio0");
    assert_eq!(o.output_line(0), Some(17));
    assert_eq!(o.output_line(1), None);
    assert_eq!(o.input_pin(27), Some(1));
    assert_eq!(o.bias, b"pull-up");
}

#[test]
fn the_channel_may_come_last_as_cap_riscv_adds_it() {
    let o = options(&["i2c", "/dev/i2c-1", "--channel", "i2c0"]);
    assert!(o.kind == BridgeKind::I2c);
    assert_eq!(o.host.bytes(), b"1");
    let o = options(&["spi", "/dev/spidev0.0", "--channel", "spi0"]);
    assert!(o.kind == BridgeKind::Spi);
    assert_eq!(o.host.bytes(), b"/dev/spidev0.0");
}

#[test]
fn bad_command_lines_are_refused() {
    assert!(
        refusal(&["gpio", "gpiochip0", "--out", "0=17"])
            .0
            .contains("`--channel NAME` is missing")
    );
    assert!(
        refusal(&["gpio", "gpiochip0", "--channel", "g"])
            .0
            .contains("no pin is mapped")
    );
    assert!(
        refusal(&[
            "gpio",
            "gpiochip0",
            "--out",
            "0=17",
            "--in",
            "1=17",
            "--channel",
            "g"
        ])
        .0
        .contains("host line 17 is mapped twice")
    );
    assert!(
        refusal(&[
            "gpio",
            "gpiochip0",
            "--out",
            "0=17",
            "--out",
            "0=18",
            "--channel",
            "g"
        ])
        .0
        .contains("pin 0 is mapped twice")
    );
    assert!(
        refusal(&["gpio", "gpiochip0", "--out", "32=17", "--channel", "g"])
            .0
            .contains("for '--out PIN=LINE'")
    );
    assert!(
        refusal(&["gpio", "gpiochip0", "--out", "017", "--channel", "g"])
            .0
            .contains("invalid value '017'")
    );
    assert!(
        refusal(&["spi", "/dev/spidev0.0", "--out", "0=1", "--channel", "s"])
            .0
            .contains("are for `gpio`")
    );
    assert!(
        refusal(&["i2c", "bus", "--channel", "i"])
            .0
            .contains("is not an I2C bus")
    );
    assert!(refusal(&["uart", "x", "--channel", "u"]).0.contains("uart"));
    assert!(
        refusal(&["spi", "--channel", "s"])
            .0
            .contains("the SPI device")
    );
    let (text, help) = refusal(&["gpio", "gpiochip0", "--chanel", "g"]);
    assert!(text.contains("unexpected argument '--chanel'"));
    assert!(help.contains("--channel"));
    assert!(
        refusal(&[
            "gpio",
            "gpiochip0",
            "--out",
            "0=17",
            "--bias",
            "up",
            "--channel",
            "g"
        ])
        .0
        .contains("up")
    );
}

#[test]
fn help_and_version_need_nothing_else() {
    assert!(options(&["--help"]).help);
    assert!(options(&["-V"]).version);
}

#[test]
fn gpio_out_becomes_one_line_of_every_output_level() {
    let o = options(&[
        "gpio",
        "gpiochip0",
        "--out",
        "0=17",
        "--out",
        "3=22",
        "--in",
        "1=27",
        "--channel",
        "gpio0",
    ]);
    let set = gpio_set_command(&o);
    assert_eq!(
        words(&set),
        [
            "sh",
            "-c",
            std::str::from_utf8(SET_SCRIPT).unwrap(),
            "sh",
            "-c",
            "gpiochip0"
        ]
    );
    let mut messages = ring();
    let slot = messages.allocate();
    messages.begin(slot, Stamp::Count(10), b"gpio0", b"out");
    messages.integer(slot, b"0", 1);
    messages.integer(slot, b"1", 1);
    messages.integer(slot, b"5", 1);
    let mut levels = 0u32;
    assert!(gpio_out(&o, &messages, slot, &mut levels));
    assert_eq!(levels, 1);
    let mut text = Phrase::new();
    gpio_levels_line(&o, levels, &mut text);
    assert_eq!(text.bytes(), b"17=1 22=0\n");
    assert!(!gpio_out(&o, &messages, slot, &mut levels));
    messages.free(slot);
    let slot = messages.allocate();
    messages.begin(slot, Stamp::Count(11), b"gpio0", b"hello");
    messages.integer(slot, b"pin-count", 32);
    assert!(!gpio_out(&o, &messages, slot, &mut levels));
    messages.free(slot);
    messages.release();
}

#[test]
fn gpio_inputs_are_read_then_watched() {
    let o = options(&[
        "gpio",
        "gpiochip0",
        "--in",
        "1=27",
        "--in",
        "10=4",
        "--bias",
        "pull-down",
        "--channel",
        "gpio0",
    ]);
    assert_eq!(
        words(&gpio_get_command(&o)),
        [
            "gpioget",
            "--numeric",
            "-c",
            "gpiochip0",
            "-b",
            "pull-down",
            "27",
            "4"
        ]
    );
    assert_eq!(
        words(&gpio_watch_command(&o)),
        [
            "sh",
            "-c",
            std::str::from_utf8(WATCH_SCRIPT).unwrap(),
            "sh",
            "-c",
            "gpiochip0",
            "-e",
            "both",
            "-b",
            "pull-down",
            "-F",
            "%o %e",
            "27",
            "4"
        ]
    );
    assert_eq!(parse_gpioget(&o, b"1 0\n"), Some(1 << 1));
    assert_eq!(parse_gpioget(&o, b"0 1\n"), Some(1 << 10));
    assert_eq!(parse_gpioget(&o, b"1\n"), None);
    assert_eq!(parse_gpioget(&o, b"1 0 1\n"), None);
    assert_eq!(parse_gpioget(&o, b"\"27\"=active \"4\"=inactive\n"), None);
    assert_eq!(parse_gpiomon_line(b"27 1"), Some((27, true)));
    assert_eq!(parse_gpiomon_line(b"4 2\r"), Some((4, false)));
    assert_eq!(parse_gpiomon_line(b"4 rising"), None);
    assert_eq!(parse_gpiomon_line(b"4"), None);
    assert_eq!(parse_gpiomon_line(b""), None);
    let mut messages = ring();
    let slot = gpio_in(&o, &mut messages, 1 << 10, (1 << 1) | (1 << 10));
    assert_eq!(
        line_of(&messages, slot),
        "(msg nil gpio0 in {:1 0x0, :10 0x1})\n"
    );
    messages.free(slot);
    messages.release();
}

fn i2c_message(
    messages: &mut Messages,
    channel: &[u8],
    kind: &[u8],
    bytes: Option<&[u8]>,
    count: Option<u64>,
) -> u16 {
    let slot = messages.allocate();
    messages.begin(slot, Stamp::Count(5), channel, kind);
    if let Some(bytes) = bytes {
        messages.bytes(slot, b"bytes", bytes);
    }
    if let Some(count) = count {
        messages.integer(slot, b"count", count);
    }
    slot
}

#[test]
fn i2c_transactions_become_i2ctransfer_command_lines() {
    let o = options(&["i2c", "1", "--channel", "i2c0"]);
    let mut messages = ring();
    let mut command = Command::new(b"");
    let slot = i2c_message(
        &mut messages,
        b"i2c0/0x48",
        b"write",
        Some(&[0x01, 0xa0]),
        None,
    );
    let Ok(request) = i2c_command(&o, &messages, slot, &mut command) else {
        panic!("taken");
    };
    assert!(
        request
            == Some(I2cRequest {
                target: 0x48,
                read: 0
            })
    );
    assert_eq!(
        words(&command),
        ["i2ctransfer", "-y", "1", "w2@0x48", "0x01", "0xa0"]
    );
    messages.free(slot);
    let slot = i2c_message(&mut messages, b"i2c0/0x48", b"read", None, Some(2));
    let Ok(request) = i2c_command(&o, &messages, slot, &mut command) else {
        panic!("taken");
    };
    assert!(
        request
            == Some(I2cRequest {
                target: 0x48,
                read: 2
            })
    );
    assert_eq!(words(&command), ["i2ctransfer", "-y", "1", "r2@0x48"]);
    messages.free(slot);
    let slot = i2c_message(
        &mut messages,
        b"i2c0/0x1D",
        b"write-read",
        Some(&[0x0f]),
        Some(1),
    );
    let Ok(request) = i2c_command(&o, &messages, slot, &mut command) else {
        panic!("taken");
    };
    assert!(
        request
            == Some(I2cRequest {
                target: 0x1d,
                read: 1
            })
    );
    assert_eq!(
        words(&command),
        ["i2ctransfer", "-y", "1", "w1@0x1d", "0x0f", "r1"]
    );
    messages.free(slot);
    let slot = i2c_message(&mut messages, b"i2c0/0x48", b"hello", None, None);
    assert!(
        i2c_command(&o, &messages, slot, &mut command)
            .ok()
            .expect("taken")
            .is_none()
    );
    messages.free(slot);
    let slot = i2c_message(&mut messages, b"i2c0/0x48", b"read", None, None);
    assert!(i2c_command(&o, &messages, slot, &mut command).is_err());
    messages.free(slot);
    let slot = i2c_message(&mut messages, b"i2c0/0x48", b"read", None, Some(257));
    assert!(i2c_command(&o, &messages, slot, &mut command).is_err());
    messages.free(slot);
    messages.release();
}

#[test]
fn i2c_targets_come_from_the_channel() {
    assert_eq!(i2c_target(b"i2c0/0x48").ok(), Some(0x48));
    assert_eq!(i2c_target(b"board/i2c0/0x7f").ok(), Some(0x7f));
    let Err(ten) = i2c_target(b"i2c0/0x123") else {
        panic!("10-bit is refused");
    };
    assert!(ten.code == b"S002");
    assert!(i2c_target(b"i2c0").is_err());
    assert!(i2c_target(b"i2c0/0xzz").is_err());
}

#[test]
fn i2ctransfer_output_is_read_as_bytes() {
    let mut out = [0u8; 4];
    assert_eq!(parse_i2ctransfer(b"0x12 0xAb\n", &mut out).ok(), Some(2));
    assert_eq!(&out[..2], &[0x12, 0xab]);
    assert_eq!(parse_i2ctransfer(b"\n", &mut out).ok(), Some(0));
    assert!(parse_i2ctransfer(b"Error: Sending messages failed", &mut out).is_err());
    assert!(parse_i2ctransfer(b"0x1 0x02", &mut out).is_err());
    assert!(parse_i2ctransfer(b"0x01 0x02 0x03 0x04 0x05", &mut out).is_err());
}

#[test]
fn answers_are_lisp_lines_on_the_target_channel() {
    let mut messages = ring();
    let slot = answer(&mut messages, b"i2c0/0x48", b"data", Some(&[0x12, 0x34]));
    assert_eq!(
        line_of(&messages, slot),
        "(msg nil i2c0/0x48 data {:bytes (byte-array [18 52])})\n"
    );
    messages.free(slot);
    let slot = answer(&mut messages, b"i2c0/0x48", b"nack", None);
    assert_eq!(line_of(&messages, slot), "(msg nil i2c0/0x48 nack {})\n");
    messages.free(slot);
    messages.release();
}

fn select(messages: &mut Messages, active: u64, mode: u64, speed: u64) -> u16 {
    let slot = messages.allocate();
    messages.begin(slot, Stamp::Count(1), b"spi0/0", b"select");
    messages.integer(slot, b"active", active);
    messages.integer(slot, b"least-significant-first", 0);
    messages.integer(slot, b"mode", mode);
    messages.integer(slot, b"speed", speed);
    slot
}

fn data(messages: &mut Messages, bytes: &[u8], reply: bool) -> u16 {
    let slot = messages.allocate();
    messages.begin(slot, Stamp::Count(2), b"spi0/0", b"data");
    messages.bytes(slot, b"bytes", bytes);
    if reply {
        messages.boolean(slot, b"reply", true);
    }
    slot
}

#[test]
fn spi_bursts_are_buffered_until_the_select_ends() {
    let o = options(&["spi", "/dev/spidev0.0", "--channel", "spi0"]);
    let mut burst = Box::new(SpiBurst::new());
    let mut messages = ring();
    let slot = select(&mut messages, 1, 3, 1_000_000);
    assert!(burst.receive(&messages, slot).ok() == Some(SpiStep::Nothing));
    messages.free(slot);
    let slot = data(&mut messages, &[1, 2, 3], false);
    assert!(burst.receive(&messages, slot).ok() == Some(SpiStep::Nothing));
    messages.free(slot);
    let slot = data(&mut messages, &[4], false);
    assert!(burst.receive(&messages, slot).ok() == Some(SpiStep::Nothing));
    messages.free(slot);
    assert_eq!(&burst.bytes[..burst.length], &[1, 2, 3, 4]);
    let slot = select(&mut messages, 0, 3, 1_000_000);
    assert!(burst.receive(&messages, slot).ok() == Some(SpiStep::Send));
    messages.free(slot);
    let config = burst.config_command(&o).expect("the settings are new");
    assert_eq!(
        words(&config),
        [
            "spi-config",
            "-d",
            "/dev/spidev0.0",
            "-m",
            "3",
            "-l",
            "0",
            "-s",
            "1000000"
        ]
    );
    assert_eq!(
        words(&spi_pipe_command(&o, burst.length)),
        ["spi-pipe", "-d", "/dev/spidev0.0", "-b", "4", "-n", "1"]
    );
    burst.applied = Some(burst.wanted);
    assert!(burst.config_command(&o).is_none());
    burst.clear();
    let slot = select(&mut messages, 0, 3, 1_000_000);
    assert!(burst.receive(&messages, slot).ok() == Some(SpiStep::Nothing));
    messages.free(slot);
    messages.release();
}

#[test]
fn a_burst_waiting_for_its_answer_goes_at_once() {
    let mut burst = Box::new(SpiBurst::new());
    let mut messages = ring();
    let slot = select(&mut messages, 1, 0, 500_000);
    assert!(burst.receive(&messages, slot).ok() == Some(SpiStep::Nothing));
    messages.free(slot);
    let slot = data(&mut messages, &[0x9f], false);
    assert!(burst.receive(&messages, slot).ok() == Some(SpiStep::Nothing));
    messages.free(slot);
    let slot = data(&mut messages, &[0, 0, 0], true);
    assert!(burst.receive(&messages, slot).ok() == Some(SpiStep::Answer { tail: 3 }));
    messages.free(slot);
    assert_eq!(burst.length, 4);
    let slot = messages.allocate();
    messages.begin(slot, Stamp::Next, b"spi0/0", b"select");
    messages.boolean(slot, b"active", false);
    assert!(burst.receive(&messages, slot).ok() == Some(SpiStep::Send));
    messages.free(slot);
    let slot = messages.allocate();
    messages.begin(slot, Stamp::Next, b"spi0/0", b"select");
    assert!(burst.receive(&messages, slot).is_err());
    messages.free(slot);
    messages.release();
}

#[test]
fn long_bursts_go_in_whole_blocks() {
    assert_eq!(spi_block(1), 1);
    assert_eq!(spi_block(4096), 4096);
    assert_eq!(spi_block(8192), 4096);
    assert_eq!(spi_block(5000), 2500);
    assert_eq!(spi_block(4099), 1);
    let burst = Box::new(SpiBurst::new());
    assert!(!burst.would_overflow(cap_riscv::bridge::SPI_BURST));
}

#[test]
fn cap_riscv_bridge_subcommand_cli_and_coloring_work() {
    use std::process::Command as ProcessCommand;

    let exe = env!("CARGO_BIN_EXE_cap-riscv");

    let help = ProcessCommand::new(exe)
        .args(["bridge", "--color", "never", "--help"])
        .output()
        .unwrap();
    assert_eq!(help.status.code(), Some(0));
    let out = String::from_utf8_lossy(&help.stdout);
    assert!(out.contains("Usage: cap-riscv bridge"), "{out}");
    assert!(!out.contains("\x1b["), "{out}");

    let colored = ProcessCommand::new(exe)
        .args(["bridge", "--color", "always", "--help"])
        .output()
        .unwrap();
    assert_eq!(colored.status.code(), Some(0));
    let cout = String::from_utf8_lossy(&colored.stdout);
    assert!(cout.contains("\x1b["), "{cout}");
    assert!(cout.contains("cap-riscv bridge"), "{cout}");

    let ver = ProcessCommand::new(exe)
        .args(["bridge", "--version"])
        .output()
        .unwrap();
    assert_eq!(ver.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&ver.stdout),
        "cap-riscv bridge 0.1.0\n"
    );

    let err = ProcessCommand::new(exe)
        .args(["bridge", "--color", "always", "--unknown-flag"])
        .output()
        .unwrap();
    assert_eq!(err.status.code(), Some(2));
    let eout = String::from_utf8_lossy(&err.stderr);
    assert!(eout.contains("\x1b["), "{eout}");
    assert!(eout.contains("Usage: cap-riscv bridge"), "{eout}");
}
