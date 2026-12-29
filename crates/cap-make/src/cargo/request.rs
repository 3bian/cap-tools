// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::command::words::Words;
use cap_common::report::color::Color;
use cap_common::text::name_buf::NameBuf;
use cap_common::text::path_buf::PathBuf;
use cap_common::text::word_buf::WordBuf;
use super::list::List;
use super::verb::Verb;

pub struct Request {
    pub all_features: bool,
    pub bin: NameBuf,
    pub color: Color,
    pub extra_args: Words,
    pub features: List,
    pub filter: NameBuf,
    pub lib_only: bool,
    pub manifest: PathBuf,
    pub message_format: WordBuf,
    pub no_default: bool,
    pub no_run: bool,
    pub packages: List,
    pub print: bool,
    pub quiet: bool,
    pub release: bool,
    pub target: NameBuf,
    pub target_dir: PathBuf,
    pub verb: Verb,
    pub verbose: bool,
    pub workspace: bool,
}

impl Request {
    pub fn bin(&self) -> Option<&[u8]> {
        if self.bin.is_empty() {
            None
        } else {
            Some(self.bin.as_slice())
        }
    }

    pub fn filter(&self) -> Option<&[u8]> {
        if self.filter.is_empty() {
            None
        } else {
            Some(self.filter.as_slice())
        }
    }

    pub fn manifest(&self) -> &[u8] {
        if self.manifest.is_empty() {
            b"Cargo.toml"
        } else {
            self.manifest.as_slice()
        }
    }

    pub fn message_format(&self) -> Option<&[u8]> {
        if self.message_format.is_empty() {
            None
        } else {
            Some(self.message_format.as_slice())
        }
    }

    pub fn new(verb: Verb) -> Request {
        Request {
            all_features: false,
            bin: NameBuf::new(),
            color: Color::Automatic,
            extra_args: Words::new(),
            features: List::new(),
            filter: NameBuf::new(),
            lib_only: false,
            manifest: PathBuf::new(),
            message_format: WordBuf::new(),
            no_default: false,
            no_run: false,
            packages: List::new(),
            print: false,
            quiet: false,
            release: false,
            target: NameBuf::new(),
            target_dir: PathBuf::new(),
            verb,
            verbose: false,
            workspace: false,
        }
    }

    pub fn set_bin(&mut self, value: &[u8]) -> bool {
        self.bin.set(value)
    }

    pub fn set_filter(&mut self, value: &[u8]) -> bool {
        self.filter.set(value)
    }

    pub fn set_manifest(&mut self, value: &[u8]) -> bool {
        self.manifest.set(value)
    }

    pub fn set_message_format(&mut self, value: &[u8]) -> bool {
        self.message_format.set(value)
    }

    pub fn set_target(&mut self, value: &[u8]) -> bool {
        self.target.set(value)
    }

    pub fn set_target_dir(&mut self, value: &[u8]) -> bool {
        self.target_dir.set(value)
    }

    pub fn target(&self) -> Option<&[u8]> {
        if self.target.is_empty() {
            None
        } else {
            Some(self.target.as_slice())
        }
    }

    pub fn target_dir(&self) -> &[u8] {
        self.target_dir.as_slice()
    }
}
