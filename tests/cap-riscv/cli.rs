// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_riscv::cli;
use cap_riscv::cli::COMMON_OPTIONS;
use cap_riscv::cli::CommandLine;
use cap_riscv::cli::ExitStatus;
use cap_riscv::cli::OptionDefinition;
use cap_riscv::cli::Settings;
use cap_riscv::cli::similarity;
use cap_riscv::error::Error;
use cap_riscv::runtime::StageDescription;

const OPTIONS: &[OptionDefinition] = &[
    OptionDefinition::flag(b"dry-run", b"Run nothing"),
    OptionDefinition::value(b"device", b"SPEC", b"A device").repeated(),
    OptionDefinition::value(b"steps", b"COUNT", b"A limit"),
    OptionDefinition::value(b"timing", b"MODE", b"Timing").with_default(b"auto"),
    OptionDefinition::value(b"memory", b"SIZE", b"RAM"),
    OptionDefinition::value(b"timeout", b"DURATION", b"A time limit"),
    OptionDefinition::value(b"target", b"TARGET", b"The machine"),
];

fn description() -> StageDescription {
    StageDescription::new(b"test", b"A test program")
        .with_arguments(b"FIRMWARE", b"The ELF file to run")
        .with_options(OPTIONS)
        .with_options(COMMON_OPTIONS)
        .with_default(b"target", b"rv32imc")
}

fn parse(arguments: &[&[u8]]) -> Result<CommandLine, Box<Error>> {
    CommandLine::parse(&description(), arguments).map_err(Box::new)
}

fn parsed(arguments: &[&[u8]]) -> CommandLine {
    match parse(arguments) {
        Ok(command_line) => command_line,
        Err(error) => panic!("refused: {}", String::from_utf8_lossy(error.text())),
    }
}

fn refusal(arguments: &[&[u8]]) -> Error {
    match parse(arguments) {
        Ok(_) => panic!("the command line is accepted"),
        Err(error) => {
            assert!(error.status == ExitStatus::Refused);
            *error
        }
    }
}

fn message(arguments: &[&[u8]]) -> Vec<u8> {
    refusal(arguments).text().to_vec()
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

fn position(haystack: &[u8], needle: &[u8]) -> usize {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
        .expect("the text is there")
}

#[test]
fn options_values_and_defaults() {
    let command_line = parsed(&[
        b"--steps=10",
        b"--device",
        b"uart",
        b"--device",
        b"gpio",
        b"-vv",
        b"firmware.elf",
    ]);
    assert!(command_line.integer(b"steps").ok() == Some(Some(10)));
    assert_eq!(command_line.value_count(b"device"), 2);
    assert_eq!(command_line.value_at(b"device", 0), b"uart");
    assert_eq!(command_line.value_at(b"device", 1), b"gpio");
    assert_eq!(command_line.value(b"timing"), Some(&b"auto"[..]));
    assert_eq!(command_line.value(b"target"), Some(&b"rv32imc"[..]));
    assert_eq!(command_line.count(b"verbose"), 2);
    assert!(!command_line.flag(b"dry-run"));
    assert_eq!(command_line.positional_count(), 1);
    assert_eq!(command_line.positional(0), b"firmware.elf");
}

#[test]
fn a_double_dash_ends_the_options() {
    let command_line = parsed(&[b"--", b"--steps"]);
    assert_eq!(command_line.positional_count(), 1);
    assert_eq!(command_line.positional(0), b"--steps");
}

#[test]
fn errors_read_as_clap_writes_them() {
    let error = refusal(&[b"--step", b"3"]);
    assert_eq!(error.text(), b"unexpected argument '--step' found");
    assert_eq!(error.code, b"C001");
    assert_eq!(
        error.help(),
        Some(&b"a similar argument exists: '--steps'"[..])
    );
    assert_eq!(message(&[b"-x"]), b"unexpected argument '-x' found");
    assert_eq!(
        message(&[b"--steps"]),
        b"a value is required for '--steps <COUNT>' but none was supplied"
    );
    assert_eq!(
        message(&[b"--steps", b"1", b"--steps", b"2"]),
        b"the argument '--steps <COUNT>' cannot be used multiple times"
    );
    assert_eq!(
        message(&[b"--dry-run=yes"]),
        b"unexpected value 'yes' for '--dry-run' found; no more were expected"
    );
}

#[test]
fn integers_take_binary_suffixes_and_hexadecimal() {
    assert!(CommandLine::parse_integer(b"n", b"4K").ok() == Some(4096));
    assert!(CommandLine::parse_integer(b"n", b"128M").ok() == Some(128 << 20));
    assert!(CommandLine::parse_integer(b"n", b"0x1000_0000").ok() == Some(0x1000_0000));
    assert!(CommandLine::parse_integer(b"n", b"ten").is_err());
    assert!(CommandLine::parse_integer(b"n", b"99999999999999G").is_err());
    assert!(CommandLine::parse_integer(b"n", b"").is_err());
    assert!(CommandLine::parse_integer(b"n", b"0x").is_err());
    let Err(error) = CommandLine::parse_integer(b"steps", b"ten") else {
        panic!("refused");
    };
    assert_eq!(error.text(), b"`--steps ten` is not a number");
}

#[test]
fn sizes_and_durations_name_their_option() {
    let command_line = parsed(&[b"--memory", b"1.5KiB", b"--timeout", b"0.1ms"]);
    assert!(command_line.size(b"memory").ok() == Some(Some(1536)));
    assert!(command_line.duration(b"timeout").ok() == Some(Some(100_000)));
    let command_line = parsed(&[b"--memory", b"1MB", b"--timeout", b"2d"]);
    let Err(error) = command_line.size(b"memory") else {
        panic!("refused");
    };
    assert_eq!(
        error.text(),
        b"`--memory 1MB`: `MB` is ambiguous; use binary units: B, KiB, MiB, GiB or TiB"
    );
    let Err(error) = command_line.duration(b"timeout") else {
        panic!("refused");
    };
    assert_eq!(
        error.text(),
        b"`--timeout 2d`: `d` is not a duration unit; use ms, s, m or h"
    );
}

#[test]
fn help_lists_options_alphabetically_with_help_last() {
    let page = CommandLine::help(&description(), false);
    let help = page.bytes();
    assert!(position(help, b"--device") < position(help, b"--dry-run"));
    assert!(position(help, b"--verbose...") < position(help, b"--version"));
    assert!(position(help, b"--version") < position(help, b"--help"));
    assert!(contains(help, b"[default: auto]"));
    assert!(contains(help, b"[default: rv32imc]"));
    assert!(help.ends_with(b"\n"));
    assert!(cli::help_width(&description()) <= cli::HELP_WIDTH);
}

#[test]
fn the_usage_line_names_the_argument() {
    let usage = CommandLine::usage(&description(), false);
    assert_eq!(usage.bytes(), b"Usage: test [OPTIONS] [FIRMWARE]");
}

#[test]
fn near_names_are_suggested() {
    let names: [&[u8]; 3] = [b"steps", b"cycles", b"timeout"];
    assert_eq!(similarity::suggest(b"step", &names), Some(&b"steps"[..]));
    assert_eq!(similarity::suggest(b"cycels", &names), Some(&b"cycles"[..]));
    assert_eq!(similarity::suggest(b"zzz", &names), None);
}

#[test]
fn the_plan_names_the_program_and_one_setting_a_line() {
    let mut settings = Settings::new();
    settings.add_parts(&[b"--harts", b" ", b"2"]);
    settings.add(b"firmware.elf");
    assert_eq!(
        cli::plan_text(b"cap-riscv", &settings).bytes(),
        b"cap-riscv would run with:\n  --harts 2\n  firmware.elf\n"
    );
    assert_eq!(settings.joined().bytes(), b"--harts 2 firmware.elf");
    assert_eq!(
        cli::plan_text(b"cap-riscv", &Settings::new()).bytes(),
        b"cap-riscv would run with:\n"
    );
}

#[test]
fn exit_codes_stop_at_120_for_firmware() {
    assert_eq!(ExitStatus::Firmware(7).code(), 7);
    assert_eq!(ExitStatus::Firmware(200).code(), 120);
    assert_eq!(ExitStatus::Refused.code(), 2);
}

#[test]
fn vlen_option_accepts_valid_widths_and_refuses_others() {
    use cap_riscv::machines::MachineChoice;
    use cap_riscv::runtime::machine_stage::MachineStage;

    let desc = MachineStage::describe(MachineChoice::Rv64);
    for (arg, expected) in [(b"128".as_slice(), 128u32), (b"256", 256), (b"512", 512)] {
        let cmd = CommandLine::parse(&desc, &[b"--target", b"rv64imafdv", b"--vlen", arg])
            .ok()
            .expect("valid vlen");
        let opts = MachineStage::options(MachineChoice::Rv64, &cmd)
            .ok()
            .expect("valid options");
        assert_eq!(opts.vlen, expected);
    }
    let cmd = CommandLine::parse(&desc, &[b"--target", b"rv64imafdv", b"--vlen", b"64"])
        .ok()
        .expect("parses as integer");
    let err = MachineStage::options(MachineChoice::Rv64, &cmd)
        .err()
        .expect("vlen=64 is refused");
    assert_eq!(err.status.code(), 2);
}
