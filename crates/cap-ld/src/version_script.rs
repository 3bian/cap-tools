// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::text::byte_stream::ByteStream;
use cap_common::window::arena::{Arena, BytePool};
use cap_common_elf::field::Field;
use cap_common_elf::version::Version;

const MAX_BYTES: usize = 1 << 20;
const NODE_REC: usize = 20;
const RULE_REC: usize = 16;

#[derive(Clone, Copy)]
struct ParseCtx {
    is_local: bool,
    node_idx: u32,
}

pub struct VersionScript {
    loaded: bool,
    next_ndx: u16,
    nodes: Option<Arena>,
    pool: Option<BytePool>,
    rules: Option<Arena>,
}

impl VersionScript {
    pub fn add_named_node(&mut self, name: &[u8], parent: &[u8]) -> (usize, u16) {
        if !name.is_empty()
            && let Some((idx, ndx)) = self.find_node_index(name)
        {
            return (idx, ndx);
        }
        if !self.ensure() {
            return (0, Version::NDX_GLOBAL);
        }
        let ndx = if name.is_empty() {
            Version::NDX_GLOBAL
        } else {
            let n = self.next_ndx;
            self.next_ndx = self.next_ndx.saturating_add(1);
            n
        };
        let name_off = self.intern(name);
        let parent_off = self.intern(parent);
        let mut rec = [0u8; NODE_REC];
        Field::put32(&mut rec, 0, name_off as u32);
        Field::put32(&mut rec, 4, name.len() as u32);
        Field::put32(&mut rec, 8, parent_off as u32);
        Field::put32(&mut rec, 12, parent.len() as u32);
        Field::set(&mut rec, 16, 2, ndx as u64);
        let idx = match &mut self.nodes {
            Some(a) => a.push(&rec).unwrap_or(0),
            None => 0,
        };
        (idx, ndx)
    }

    fn add_rule(&mut self, node_idx: u32, is_local: bool, pattern: &[u8]) {
        if !self.ensure() || pattern.is_empty() {
            return;
        }
        let pat_off = self.intern(pattern);
        let mut rec = [0u8; RULE_REC];
        Field::put32(&mut rec, 0, node_idx);
        Field::put32(&mut rec, 4, pat_off as u32);
        Field::put32(&mut rec, 8, pattern.len() as u32);
        rec[12] = is_local as u8;
        if let Some(a) = &mut self.rules {
            let _ = a.push(&rec);
        }
    }

    fn ensure(&mut self) -> bool {
        if self.nodes.is_none() {
            self.nodes = Arena::new(NODE_REC, 16);
        }
        if self.rules.is_none() {
            self.rules = Arena::new(RULE_REC, 64);
        }
        if self.pool.is_none() {
            self.pool = BytePool::new(4096);
        }
        self.nodes.is_some() && self.rules.is_some() && self.pool.is_some()
    }

    pub fn find_node(&self, name: &[u8]) -> Option<u16> {
        match self.find_node_index(name) {
            Some((_, ndx)) => Some(ndx),
            None => None,
        }
    }

    fn find_node_index(&self, name: &[u8]) -> Option<(usize, u16)> {
        let count = self.node_count();
        let mut buf = [0u8; 256];
        let mut pbuf = [0u8; 256];
        let mut i = 0;
        while i < count {
            let (nl, _, ndx) = self.node_info(i, &mut buf, &mut pbuf);
            if nl == name.len() && &buf[..nl] == name {
                return Some((i, ndx));
            }
            i += 1;
        }
        None
    }

    pub fn finish(&mut self) {
        if let Some(mut a) = self.nodes {
            a.free();
            self.nodes = None;
        }
        if let Some(mut a) = self.rules {
            a.free();
            self.rules = None;
        }
        if let Some(mut p) = self.pool {
            p.free();
            self.pool = None;
        }
    }

    pub fn has_named_nodes(&self) -> bool {
        let count = self.node_count();
        let mut buf = [0u8; 8];
        let mut pbuf = [0u8; 8];
        let mut i = 0;
        while i < count {
            let (nl, _, ndx) = self.node_info(i, &mut buf, &mut pbuf);
            if nl > 0 && ndx >= 2 {
                return true;
            }
            i += 1;
        }
        false
    }

    fn intern(&mut self, bytes: &[u8]) -> usize {
        if bytes.is_empty() {
            return 0;
        }
        match &mut self.pool {
            Some(p) => p.append(bytes).unwrap_or(0),
            None => 0,
        }
    }

    pub fn is_loaded(&self) -> bool {
        self.loaded
    }

    pub fn load(&mut self, system: &mut System, path: &[u8]) -> Result<(), &'static [u8]> {
        let file = match system.open(path, Access::Read) {
            Ok(f) => f,
            Err(_) => return Err(b"cannot open version script"),
        };
        let mut pool = match BytePool::new(4096) {
            Some(p) => p,
            None => {
                system.close(file);
                return Err(b"out of memory reading version script");
            }
        };
        let mut chunk = [0u8; 4096];
        let mut total = 0usize;
        loop {
            match system.read(file, &mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    if total + n > MAX_BYTES {
                        pool.free();
                        system.close(file);
                        return Err(b"version script exceeds 1 MiB");
                    }
                    if pool.append(&chunk[..n]).is_none() {
                        pool.free();
                        system.close(file);
                        return Err(b"out of memory reading version script");
                    }
                    total += n;
                }
                Err(_) => {
                    pool.free();
                    system.close(file);
                    return Err(b"cannot read version script");
                }
            }
        }
        system.close(file);
        let mut buf = [0u8; 65536];
        let take = if total <= buf.len() { total } else { buf.len() };
        let got = pool.read(0, take, &mut buf);
        pool.free();
        match self.parse_bytes(&buf[..got]) {
            Ok(()) => {
                self.loaded = true;
                Ok(())
            }
            Err(_) => Err(b"malformed version script"),
        }
    }

    pub fn match_symbol(&self, sym: &[u8]) -> Option<(bool, u16)> {
        let rules = match self.rules {
            Some(a) => a,
            None => return None,
        };
        let nodes = match self.nodes {
            Some(a) => a,
            None => return None,
        };
        let pool = match self.pool {
            Some(p) => p,
            None => return None,
        };
        let mut wildcard_hit: Option<(bool, u16)> = None;
        let mut rec = [0u8; RULE_REC];
        let mut nrec = [0u8; NODE_REC];
        let mut pbuf = [0u8; 512];
        let mut i = 0;
        while i < rules.length() {
            if !rules.get(i, &mut rec) {
                i += 1;
                continue;
            }
            let node_idx = Field::get32(&rec, 0) as usize;
            let pat_off = Field::get32(&rec, 4) as usize;
            let pat_len = Field::get32(&rec, 8) as usize;
            let is_local = rec[12] != 0;
            if pat_len > pbuf.len() {
                i += 1;
                continue;
            }
            let got = pool.read(pat_off, pat_len, &mut pbuf);
            let pat = &pbuf[..got];
            let ndx = if nodes.get(node_idx, &mut nrec) {
                Field::get(&nrec, 16, 2) as u16
            } else {
                Version::NDX_GLOBAL
            };
            if !has_wildcard(pat) {
                if pat == sym {
                    return Some((is_local, ndx));
                }
            } else if wildcard_hit.is_none() && crate::options::matches(pat, sym) {
                wildcard_hit = Some((is_local, ndx));
            }
            i += 1;
        }
        wildcard_hit
    }

    pub fn new() -> VersionScript {
        VersionScript {
            loaded: false,
            next_ndx: 2,
            nodes: None,
            pool: None,
            rules: None,
        }
    }

    pub fn node_count(&self) -> usize {
        match self.nodes {
            Some(a) => a.length(),
            None => 0,
        }
    }

    pub fn node_info(
        &self,
        idx: usize,
        name_out: &mut [u8],
        parent_out: &mut [u8],
    ) -> (usize, usize, u16) {
        let mut rec = [0u8; NODE_REC];
        let ok = match self.nodes {
            Some(a) => a.get(idx, &mut rec),
            None => false,
        };
        if !ok {
            return (0, 0, Version::NDX_GLOBAL);
        }
        let name_off = Field::get32(&rec, 0) as usize;
        let name_len = Field::get32(&rec, 4) as usize;
        let parent_off = Field::get32(&rec, 8) as usize;
        let parent_len = Field::get32(&rec, 12) as usize;
        let ndx = Field::get(&rec, 16, 2) as u16;
        let (nl, pl) = match self.pool {
            Some(p) => (
                p.read(name_off, name_len, name_out),
                p.read(parent_off, parent_len, parent_out),
            ),
            None => (0, 0),
        };
        (nl, pl, ndx)
    }

    pub fn parse_bytes(&mut self, bytes: &[u8]) -> Result<(), usize> {
        if !self.ensure() {
            return Err(0);
        }
        let mut stream = ByteStream::new(bytes);
        self.parse_version_script(&mut stream)?;
        self.loaded = true;
        Ok(())
    }

    fn parse_extern_block(&mut self, s: &mut ByteStream<'_>, ctx: ParseCtx) -> Result<(), usize> {
        skip_ws_and_comments(s);
        let _lang = take_string(s)?;
        skip_ws_and_comments(s);
        s.expect(b"{")?;
        loop {
            skip_ws_and_comments(s);
            if s.eat_byte(b'}') {
                break;
            }
            if s.eat_byte(b';') {
                continue;
            }
            let pat = take_pattern(s)?;
            self.add_rule(ctx.node_idx, ctx.is_local, pat);
            skip_ws_and_comments(s);
            let _ = s.eat_byte(b';');
        }
        skip_ws_and_comments(s);
        let _ = s.eat_byte(b';');
        Ok(())
    }

    fn parse_version_item(&mut self, s: &mut ByteStream<'_>, ctx: ParseCtx) -> Result<(), usize> {
        skip_ws_and_comments(s);
        if s.eat_byte(b';') {
            return Ok(());
        }
        let saved = *s;
        let word = take_word(s);
        if word == b"extern" {
            skip_ws_and_comments(s);
            if s.peek() == Some(b'"') {
                return self.parse_extern_block(s, ctx);
            }
        }
        *s = saved;
        let pat = take_pattern(s)?;
        self.add_rule(ctx.node_idx, ctx.is_local, pat);
        skip_ws_and_comments(s);
        s.expect(b";")?;
        Ok(())
    }

    fn parse_version_node(&mut self, s: &mut ByteStream<'_>) -> Result<(), usize> {
        skip_ws_and_comments(s);
        let name = if s.peek() == Some(b'{') {
            b"" as &[u8]
        } else {
            let w = take_word(s);
            if w.is_empty() {
                return Err(s.offset());
            }
            w
        };
        skip_ws_and_comments(s);
        s.expect(b"{")?;
        let (node_idx, _) = self.add_named_node(name, b"");
        let mut ctx = ParseCtx {
            is_local: false,
            node_idx: node_idx as u32,
        };
        loop {
            skip_ws_and_comments(s);
            if s.eat_byte(b'}') {
                break;
            }
            if s.is_empty() {
                return Err(s.offset());
            }
            ctx = self.parse_version_section(s, ctx)?;
        }
        skip_ws_and_comments(s);
        let parent = if s.peek() == Some(b';') {
            b"" as &[u8]
        } else {
            take_word(s)
        };
        if !parent.is_empty() {
            let parent_off = self.intern(parent);
            let mut rec = [0u8; NODE_REC];
            if let Some(a) = &self.nodes
                && a.get(node_idx, &mut rec)
            {
                Field::put32(&mut rec, 8, parent_off as u32);
                Field::put32(&mut rec, 12, parent.len() as u32);
                let _ = a.set(node_idx, &rec);
            }
        }
        skip_ws_and_comments(s);
        s.expect(b";")?;
        Ok(())
    }

    fn parse_version_script(&mut self, s: &mut ByteStream<'_>) -> Result<(), usize> {
        loop {
            skip_ws_and_comments(s);
            if s.is_empty() {
                return Ok(());
            }
            if s.eat_byte(b';') {
                continue;
            }
            self.parse_version_node(s)?;
        }
    }

    fn parse_version_section(
        &mut self,
        s: &mut ByteStream<'_>,
        mut ctx: ParseCtx,
    ) -> Result<ParseCtx, usize> {
        skip_ws_and_comments(s);
        let saved = *s;
        let label = take_word(s);
        skip_ws_and_comments(s);
        if (label == b"global" || label == b"local") && s.eat_byte(b':') {
            ctx.is_local = label == b"local";
            loop {
                skip_ws_and_comments(s);
                if s.is_empty() || s.peek() == Some(b'}') {
                    break;
                }
                let check = *s;
                let next_w = take_word(s);
                skip_ws_and_comments(s);
                if (next_w == b"global" || next_w == b"local") && s.peek() == Some(b':') {
                    *s = check;
                    break;
                }
                *s = check;
                self.parse_version_item(s, ctx)?;
            }
            return Ok(ctx);
        }
        *s = saved;
        self.parse_version_item(s, ctx)?;
        Ok(ctx)
    }
}

fn has_wildcard(pat: &[u8]) -> bool {
    let mut i = 0;
    while i < pat.len() {
        let c = pat[i];
        if c == b'*' || c == b'?' || c == b'[' {
            return true;
        }
        i += 1;
    }
    false
}

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric()
        || b == b'_'
        || b == b'.'
        || b == b'-'
        || b == b'*'
        || b == b'?'
        || b == b'['
        || b == b']'
        || b == b'$'
        || b == b'@'
        || b == b'+'
        || b == b'~'
        || b == b'<'
        || b == b'>'
        || b == b'&'
        || b == b'('
        || b == b')'
        || b == b','
        || b == b'/'
}

fn skip_ws_and_comments(s: &mut ByteStream<'_>) {
    loop {
        s.skip_ascii_ws();
        if s.starts_with(b"/*") {
            s.advance(2);
            while !s.is_empty() && !s.starts_with(b"*/") {
                s.advance(1);
            }
            let _ = s.eat(b"*/");
            continue;
        }
        if s.starts_with(b"#") || s.starts_with(b"//") {
            while let Some(b) = s.next() {
                if b == b'\n' {
                    break;
                }
            }
            continue;
        }
        break;
    }
}

fn take_pattern<'a>(s: &mut ByteStream<'a>) -> Result<&'a [u8], usize> {
    skip_ws_and_comments(s);
    if s.peek() == Some(b'"') {
        return take_string(s);
    }
    let start = s.offset();
    while let Some(b) = s.peek() {
        if b == b';' || b == b'}' || b == b'{' || b.is_ascii_whitespace() {
            break;
        }
        if b == b'/' && (s.peek_at(1) == Some(b'*') || s.peek_at(1) == Some(b'/')) {
            break;
        }
        s.advance(1);
    }
    let pat = s.slice_from(start);
    if pat.is_empty() {
        Err(start)
    } else {
        Ok(pat)
    }
}

fn take_string<'a>(s: &mut ByteStream<'a>) -> Result<&'a [u8], usize> {
    s.expect(b"\"")?;
    let start = s.offset();
    while let Some(b) = s.peek() {
        if b == b'"' {
            let text = s.slice_from(start);
            s.advance(1);
            return Ok(text);
        }
        s.advance(1);
    }
    Err(start)
}

fn take_word<'a>(s: &mut ByteStream<'a>) -> &'a [u8] {
    s.take_while(is_word_byte)
}
