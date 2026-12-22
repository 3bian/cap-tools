// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub const NAME: usize = 260;
pub const SHORT_NAME: usize = 64;
pub const TEXT: usize = 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Name {
    pub bytes: [u8; NAME],
    pub length: usize,
}

impl Name {
    pub fn new() -> Name {
        Name {
            bytes: [0; NAME],
            length: 0,
        }
    }

    pub fn from(text: &[u8]) -> Option<Name> {
        if text.len() > NAME {
            return None;
        }
        let mut n = Name::new();
        n.bytes[..text.len()].copy_from_slice(text);
        n.length = text.len();
        Some(n)
    }

    pub fn get(&self) -> &[u8] {
        &self.bytes[..self.length]
    }

    pub fn is(&self, text: &[u8]) -> bool {
        self.get() == text
    }

    pub fn is_empty(&self) -> bool {
        self.length == 0
    }

    pub fn short(&self) -> Option<ShortName> {
        ShortName::from(self.get())
    }

    pub fn short_or_empty(&self) -> ShortName {
        match self.short() {
            Some(n) => n,
            None => ShortName::new(),
        }
    }

    pub fn short_hashed(&self) -> ShortName {
        if let Some(s) = self.short() {
            return s;
        }
        let mut h: u32 = 2166136261;
        let mut i = 0;
        while i < self.length {
            h ^= self.bytes[i] as u32;
            h = h.wrapping_mul(16777619);
            i += 1;
        }
        let mut s = ShortName::new();
        let prefix = SHORT_NAME - 9;
        s.bytes[..prefix].copy_from_slice(&self.bytes[..prefix]);
        s.bytes[prefix] = b'#';
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut k = 0;
        while k < 8 {
            let shift = (7 - k) * 4;
            s.bytes[prefix + 1 + k] = HEX[((h >> shift) & 0xf) as usize];
            k += 1;
        }
        s.length = SHORT_NAME;
        s
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ShortName {
    pub bytes: [u8; SHORT_NAME],
    pub length: usize,
}

impl ShortName {
    pub fn new() -> ShortName {
        ShortName {
            bytes: [0; SHORT_NAME],
            length: 0,
        }
    }

    pub fn from(text: &[u8]) -> Option<ShortName> {
        if text.len() > SHORT_NAME {
            return None;
        }
        let mut n = ShortName::new();
        n.bytes[..text.len()].copy_from_slice(text);
        n.length = text.len();
        Some(n)
    }

    pub fn get(&self) -> &[u8] {
        &self.bytes[..self.length]
    }

    pub fn is(&self, text: &[u8]) -> bool {
        self.get() == text
    }

    pub fn is_empty(&self) -> bool {
        self.length == 0
    }

    pub fn name(&self) -> Name {
        let mut n = Name::new();
        n.bytes[..self.length].copy_from_slice(self.get());
        n.length = self.length;
        n
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Text {
    pub bytes: [u8; TEXT],
    pub length: usize,
    pub full: bool,
}

impl Text {
    pub fn new() -> Text {
        Text {
            bytes: [0; TEXT],
            length: 0,
            full: false,
        }
    }

    pub fn put(&mut self, text: &[u8]) {
        if self.length + text.len() > TEXT {
            self.full = true;
            return;
        }
        self.bytes[self.length..self.length + text.len()].copy_from_slice(text);
        self.length += text.len();
    }

    pub fn number(&mut self, v: i64) {
        let mut digits = [0u8; 21];
        let n = cap_common::text::number::signed(v, &mut digits);
        self.put(&digits[..n]);
    }

    pub fn string(&mut self, text: &[u8]) {
        self.put(b"\"");
        let mut i = 0;
        while i < text.len() {
            let b = text[i];
            if b == b'"' || b == b'\\' {
                self.put(&[b'\\', b]);
            } else if b == b'\n' {
                self.put(b"\\n");
            } else {
                self.put(&[b]);
            }
            i += 1;
        }
        self.put(b"\"");
    }

    pub fn get(&self) -> &[u8] {
        &self.bytes[..self.length]
    }

    pub fn clear(&mut self) {
        self.length = 0;
        self.full = false;
    }
}
