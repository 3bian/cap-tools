// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cli::OptionDefinition;

#[derive(Clone, Copy)]
pub struct StageDescription {
    pub about: &'static [u8],
    pub after_help: Option<&'static [u8]>,
    pub arguments: Option<(&'static [u8], &'static [u8])>,
    pub name: &'static [u8],
    pub groups: [&'static [OptionDefinition]; 4],
    pub group_count: usize,
    pub defaults: [(&'static [u8], &'static [u8]); 4],
    pub default_count: usize,
}

impl StageDescription {
    pub fn default_of(&self, long: &[u8]) -> Option<&'static [u8]> {
        let mut index = 0;
        while index < self.default_count {
            if self.defaults[index].0 == long {
                return Some(self.defaults[index].1);
            }
            index += 1;
        }
        None
    }

    pub const fn new(name: &'static [u8], about: &'static [u8]) -> StageDescription {
        StageDescription {
            about,
            after_help: None,
            arguments: None,
            name,
            groups: [&[], &[], &[], &[]],
            group_count: 0,
            defaults: [(b"", b""); 4],
            default_count: 0,
        }
    }

    pub fn with_arguments(
        self,
        value_name: &'static [u8],
        help: &'static [u8],
    ) -> StageDescription {
        let mut description = self;
        description.arguments = Some((value_name, help));
        description
    }

    pub fn with_default(self, long: &'static [u8], value: &'static [u8]) -> StageDescription {
        let mut description = self;
        if description.default_count < 4 {
            description.defaults[description.default_count] = (long, value);
            description.default_count += 1;
        }
        description
    }

    pub fn with_options(self, options: &'static [OptionDefinition]) -> StageDescription {
        let mut description = self;
        if description.group_count < 4 {
            description.groups[description.group_count] = options;
            description.group_count += 1;
        }
        description
    }
}
