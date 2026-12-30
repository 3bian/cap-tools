// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::text::number::decimal;
use crate::text::words::append;

use super::page::{POOL, Page};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Evicted,
    Pool,
    Ring,
    System(i32),
    Beyond,
}

impl Error {
    pub fn code(self) -> &'static str {
        match self {
            Error::Evicted => "C003",
            Error::Pool => "C002",
            Error::Ring => "C002",
            Error::System(_) => "C006",
            Error::Beyond => "R010",
        }
    }

    pub fn format_context(
        self,
        operation: &[u8],
        path: &[u8],
        window_pages: u32,
        out: &mut [u8],
    ) -> usize {
        let mut n = 0;
        n = append(out, n, b"window ");
        if !operation.is_empty() {
            n = append(out, n, operation);
            n = append(out, n, b" ");
        }
        n = append(out, n, b"failed: ");
        n = append(out, n, self.reason());
        if let Error::System(errno) = self {
            n = append(out, n, b" (errno ");
            let mut db = [0u8; 24];
            if errno < 0 {
                n = append(out, n, b"-");
                let dn = decimal(errno.unsigned_abs() as u64, &mut db);
                n = append(out, n, &db[..dn]);
            } else {
                let dn = decimal(errno as u64, &mut db);
                n = append(out, n, &db[..dn]);
            }
            n = append(out, n, b")");
        }
        if !path.is_empty() {
            let max_path = 64;
            let snippet = if path.len() > max_path {
                &path[path.len() - max_path..]
            } else {
                path
            };
            n = append(out, n, b" on `");
            n = append(out, n, snippet);
            n = append(out, n, b"`");
        }
        let mut db = [0u8; 24];
        if window_pages > 0 {
            n = append(out, n, b" [--window-pages=");
            let dn = decimal(window_pages as u64, &mut db);
            n = append(out, n, &db[..dn]);
            n = append(out, n, b", pool=");
        } else {
            n = append(out, n, b" [pool=");
        }
        let dn = decimal(Page::in_use() as u64, &mut db);
        n = append(out, n, &db[..dn]);
        n = append(out, n, b"/");
        let dn = decimal(POOL as u64, &mut db);
        n = append(out, n, &db[..dn]);
        n = append(
            out,
            n,
            b"; hint: try --window-pages 2 --temp-dir /tmp on constrained guests]",
        );
        n
    }

    pub fn reason(self) -> &'static [u8] {
        match self {
            Error::Evicted => b"page evicted before flush",
            Error::Pool => b"page pool exhausted",
            Error::Ring => b"window ring exhausted",
            Error::System(_) => b"OS I/O error",
            Error::Beyond => b"offset beyond file end",
        }
    }
}
