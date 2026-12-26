// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_riscv::cli;
use cap_riscv::machines::MachineChoice;
use cap_riscv::runtime::machine_stage::MachineStage;

const CHOICES: [MachineChoice; 4] = [
    MachineChoice::Rv32,
    MachineChoice::Rv64,
    MachineChoice::Rv64y,
    MachineChoice::Cheriot,
];

#[test]
fn every_machines_help_fits_the_terminal() {
    for choice in CHOICES {
        let description = MachineStage::describe(choice);
        let width = cli::help_width(&description);
        assert!(
            width <= cli::HELP_WIDTH,
            "{}: {width} columns",
            String::from_utf8_lossy(choice.name())
        );
        assert!(!cli::CommandLine::help(&description, false).overflowed());
    }
}

#[test]
fn cheriot_timebase_follows_cheriot_sim() {
    let description = MachineStage::describe(MachineChoice::Cheriot);
    assert_eq!(description.default_of(b"timebase"), Some(&b"1000000"[..]));
    let description = MachineStage::describe(MachineChoice::Rv32);
    assert_eq!(description.default_of(b"timebase"), Some(&b"10000000"[..]));
}
