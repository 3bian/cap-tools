// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DriverCommand {
    Build,
    Cache,
    Check,
    Convert,
    Install,
    Watch,
}

impl DriverCommand {
    pub fn parse(name: &[u8]) -> Option<DriverCommand> {
        if name == b"build" {
            Some(DriverCommand::Build)
        } else if name == b"check" {
            Some(DriverCommand::Check)
        } else if name == b"convert" {
            Some(DriverCommand::Convert)
        } else if name == b"watch" {
            Some(DriverCommand::Watch)
        } else if name == b"cache" {
            Some(DriverCommand::Cache)
        } else if name == b"install" {
            Some(DriverCommand::Install)
        } else {
            None
        }
    }
}
