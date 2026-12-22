// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::error::Error;
use super::page::{Page, SIZE};
use super::window::Window;
use crate::system::file::File;
use crate::system::system::System;

pub struct Output {
    window: Window,
    current: Option<Page>,
    next: u64,
    written: u64,
}

impl Output {
    pub fn new(system: &mut System, file: File, pages: u32) -> Result<Output, Error> {
        let window = Window::new(system, Some(file), pages)?;
        Ok(Output {
            window,
            current: None,
            next: 0,
            written: 0,
        })
    }

    pub fn write(&mut self, system: &mut System, bytes: &[u8]) -> Result<(), Error> {
        let mut i = 0;
        while i < bytes.len() {
            let page = match self.current {
                Some(page) if page.length() < SIZE => page,
                _ => {
                    let page = self.window.evict(system)?;
                    page.set_number(self.next);
                    page.set_dirty(true);
                    self.next += 1;
                    self.current = Some(page);
                    page
                }
            };
            let length = page.length();
            let mut room = SIZE - length;
            if room > bytes.len() - i {
                room = bytes.len() - i;
            }
            page.write(length, &bytes[i..i + room]);
            page.set_length(length + room);
            i += room;
        }
        self.written += bytes.len() as u64;
        Ok(())
    }

    pub fn length(&self) -> u64 {
        self.written
    }

    pub fn finish(&mut self, system: &mut System) -> Result<u64, Error> {
        self.current = None;
        self.window.finish(system)?;
        Ok(self.written)
    }
}
