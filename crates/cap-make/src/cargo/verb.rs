// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Verb {
    Build,
    Check,
    Clean,
    Clippy,
    Fmt,
    Help,
    LocateProject,
    Metadata,
    Pkgid,
    Run,
    Rustc,
    Test,
    Tree,
    VerifyProject,
    Version,
}

impl Verb {
    pub fn parse(name: &[u8]) -> Option<Verb> {
        match name {
            b"b" | b"build" => Some(Verb::Build),
            b"c" | b"check" => Some(Verb::Check),
            b"clean" => Some(Verb::Clean),
            b"clippy" => Some(Verb::Clippy),
            b"fmt" => Some(Verb::Fmt),
            b"help" => Some(Verb::Help),
            b"locate-project" => Some(Verb::LocateProject),
            b"metadata" => Some(Verb::Metadata),
            b"pkgid" => Some(Verb::Pkgid),
            b"r" | b"run" => Some(Verb::Run),
            b"rustc" => Some(Verb::Rustc),
            b"t" | b"test" => Some(Verb::Test),
            b"tree" => Some(Verb::Tree),
            b"verify-project" => Some(Verb::VerifyProject),
            b"version" => Some(Verb::Version),
            _ => None,
        }
    }
}
