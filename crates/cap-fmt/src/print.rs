// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

mod buf;
mod clojure;
mod cst;
mod layout;
mod pretty;
mod wrap;

use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;

use self::buf::Buf;
use self::clojure::{format_clojure, format_clojure_pretty};
use self::layout::format_canonical;
use self::pretty::format_pretty;

pub struct Print {
    file: File,
}

impl Print {
    pub fn new(file: File) -> Print {
        Print { file }
    }

    pub fn run(&mut self, system: &mut System, input: File) -> bool {
        let mut src = match Buf::read_file(system, input) {
            Some(b) => b,
            None => return false,
        };
        let mut out = match Buf::new(src.len() + 64) {
            Some(b) => b,
            None => {
                src.free();
                return false;
            }
        };
        let ok = format_canonical(&src, &mut out) && out.write_file(system, self.file);
        src.free();
        out.free();
        ok
    }

    pub fn run_clojure(&mut self, system: &mut System, input: File) -> bool {
        let mut src = match Buf::read_file(system, input) {
            Some(b) => b,
            None => return false,
        };
        let mut out = match Buf::new(src.len() + 64) {
            Some(b) => b,
            None => {
                src.free();
                return false;
            }
        };
        let ok = format_clojure(&src, &mut out) && out.write_file(system, self.file);
        src.free();
        out.free();
        ok
    }

    pub fn run_clojure_pretty(&mut self, system: &mut System, input: File) -> bool {
        let mut src = match Buf::read_file(system, input) {
            Some(b) => b,
            None => return false,
        };
        let mut out = match Buf::new(src.len() + 64) {
            Some(b) => b,
            None => {
                src.free();
                return false;
            }
        };
        let ok = format_clojure_pretty(&src, &mut out) && out.write_file(system, self.file);
        src.free();
        out.free();
        ok
    }

    pub fn run_pretty(&mut self, system: &mut System, input: File) -> bool {
        let mut src = match Buf::read_file(system, input) {
            Some(b) => b,
            None => return false,
        };
        let mut out = match Buf::new(src.len() + 64) {
            Some(b) => b,
            None => {
                src.free();
                return false;
            }
        };
        let ok = format_pretty(&src, &mut out) && out.write_file(system, self.file);
        src.free();
        out.free();
        ok
    }
}

pub fn format_file_clojure_in_place(system: &mut System, path: &[u8]) -> bool {
    format_file_in_place_mode(system, path, true)
}

pub fn format_file_in_place(system: &mut System, path: &[u8]) -> bool {
    format_file_in_place_mode(system, path, false)
}

fn format_file_in_place_mode(system: &mut System, path: &[u8], clojure: bool) -> bool {
    let input = match system.open(path, Access::Read) {
        Ok(f) => f,
        Err(_) => return false,
    };
    let mut src = match Buf::read_file(system, input) {
        Some(b) => b,
        None => {
            system.close(input);
            return false;
        }
    };
    system.close(input);

    let mut out = match Buf::new(src.len() + 64) {
        Some(b) => b,
        None => {
            src.free();
            return false;
        }
    };
    let formatted = if clojure {
        format_clojure(&src, &mut out)
    } else {
        format_canonical(&src, &mut out)
    };
    if !formatted {
        src.free();
        out.free();
        return false;
    }
    if out.equal_to(&src) {
        src.free();
        out.free();
        return true;
    }
    let output = match system.open(path, Access::Write) {
        Ok(f) => f,
        Err(_) => {
            src.free();
            out.free();
            return false;
        }
    };
    let ok = out.write_file(system, output);
    system.close(output);
    src.free();
    out.free();
    ok
}
