// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::system::file::File;
use crate::system::system::System;

use super::error::Error;
use super::page::{Page, SIZE};
use super::window::Window;

const BUF: usize = 1024;

pub struct Output {
    window: Window,
    current: Option<Page>,
    next: u64,
    written: u64,
    buf: [u8; BUF],
    buf_used: usize,
}

impl Output {
    pub fn finish(&mut self, system: &mut System) -> Result<u64, Error> {
        let first = self.flush_buf(system);
        self.current = None;
        let second = self.window.finish(system);
        first?;
        second?;
        Ok(self.written)
    }

    pub fn length(&self) -> u64 {
        self.written
    }

    pub fn new(system: &mut System, file: File, pages: u32) -> Result<Output, Error> {
        let window = Window::new(system, Some(file), pages)?;
        Ok(Output {
            window,
            current: None,
            next: 0,
            written: 0,
            buf: [0; BUF],
            buf_used: 0,
        })
    }

    pub fn write(&mut self, system: &mut System, bytes: &[u8]) -> Result<(), Error> {
        self.written += bytes.len() as u64;
        if bytes.len() <= BUF - self.buf_used {
            self.buf[self.buf_used..self.buf_used + bytes.len()].copy_from_slice(bytes);
            self.buf_used += bytes.len();
            return Ok(());
        }
        self.flush_buf(system)?;
        if bytes.len() < BUF {
            self.buf[..bytes.len()].copy_from_slice(bytes);
            self.buf_used = bytes.len();
            return Ok(());
        }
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
        Ok(())
    }

    fn flush_buf(&mut self, system: &mut System) -> Result<(), Error> {
        if self.buf_used == 0 {
            return Ok(());
        }
        let len = self.buf_used;
        self.buf_used = 0;
        let mut i = 0;
        while i < len {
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
            if room > len - i {
                room = len - i;
            }
            page.write(length, &self.buf[i..i + room]);
            page.set_length(length + room);
            i += room;
        }
        Ok(())
    }
}
