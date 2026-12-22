// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::words::copy;

pub const NONE: u32 = u32::MAX;
pub const ITEMS: usize = 65536;
pub const TEXT: usize = 1 << 20;
pub const FILES: usize = 128;
pub const PATH: usize = 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Integer,
    Text,
    Symbol,
    Keyword,
    Boolean,
    List,
    Vector,
    Map,
}

impl Shape {
    pub fn is_sequence(self) -> bool {
        self == Shape::List || self == Shape::Vector || self == Shape::Map
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Origin {
    pub file: u16,
    pub line: u32,
    pub column: u32,
    pub layer: u16,
}

impl Origin {
    pub const NOWHERE: Origin = Origin {
        file: u16::MAX,
        line: 0,
        column: 0,
        layer: 0,
    };
}

#[derive(Clone, Copy)]
pub struct Item {
    pub shape: Shape,
    pub negative: bool,
    pub value: u64,
    pub text: u32,
    pub text_length: u32,
    pub first: u32,
    pub last: u32,
    pub count: u32,
    pub next: u32,
    pub origin: Origin,
}

impl Item {
    const BLANK: Item = Item {
        shape: Shape::Boolean,
        negative: false,
        value: 0,
        text: 0,
        text_length: 0,
        first: NONE,
        last: NONE,
        count: 0,
        next: NONE,
        origin: Origin::NOWHERE,
    };
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    Full,
    Usage,
    Content,
}

pub struct Store {
    items: [Item; ITEMS],
    count: usize,
    text: [u8; TEXT],
    text_count: usize,
    paths: [[u8; PATH]; FILES],
    path_lengths: [usize; FILES],
    files: usize,
    sdk: [u8; PATH],
    sdk_length: usize,
}

impl Store {
    pub const fn new() -> Store {
        Store {
            items: [Item::BLANK; ITEMS],
            count: 0,
            text: [0; TEXT],
            text_count: 0,
            paths: [[0; PATH]; FILES],
            path_lengths: [0; FILES],
            files: 0,
            sdk: [0; PATH],
            sdk_length: 0,
        }
    }

    pub fn file(&mut self, path: &[u8]) -> Result<u16, Stop> {
        let mut i = 0;
        while i < self.files {
            if &self.paths[i][..self.path_lengths[i]] == path {
                return Ok(i as u16);
            }
            i += 1;
        }
        if self.files == FILES || path.len() > PATH {
            return Err(Stop::Full);
        }
        self.path_lengths[self.files] = copy(&mut self.paths[self.files], path);
        self.files += 1;
        Ok((self.files - 1) as u16)
    }

    pub fn path(&self, file: u16) -> &[u8] {
        if file as usize >= self.files {
            return b"";
        }
        &self.paths[file as usize][..self.path_lengths[file as usize]]
    }

    pub fn set_sdk(&mut self, path: &[u8]) {
        self.sdk_length = copy(&mut self.sdk, path);
    }

    pub fn reset(&mut self) {
        self.count = 0;
        self.text_count = 0;
        self.files = 0;
        self.sdk_length = 0;
    }

    pub fn sdk(&self) -> &[u8] {
        &self.sdk[..self.sdk_length]
    }

    fn add(&mut self, item: Item) -> Result<u32, Stop> {
        if self.count == ITEMS {
            return Err(Stop::Full);
        }
        self.items[self.count] = item;
        self.count += 1;
        Ok((self.count - 1) as u32)
    }

    fn add_text(&mut self, bytes: &[u8]) -> Result<u32, Stop> {
        if self.text_count + bytes.len() > TEXT {
            return Err(Stop::Full);
        }
        let at = self.text_count;
        self.text[at..at + bytes.len()].copy_from_slice(bytes);
        self.text_count += bytes.len();
        Ok(at as u32)
    }

    pub fn integer(&mut self, magnitude: u64, negative: bool, origin: Origin) -> Result<u32, Stop> {
        let mut item = Item::BLANK;
        item.shape = Shape::Integer;
        item.value = magnitude;
        item.negative = negative && magnitude != 0;
        item.origin = origin;
        self.add(item)
    }

    pub fn boolean(&mut self, value: bool, origin: Origin) -> Result<u32, Stop> {
        let mut item = Item::BLANK;
        item.value = if value { 1 } else { 0 };
        item.origin = origin;
        self.add(item)
    }

    pub fn word(&mut self, shape: Shape, bytes: &[u8], origin: Origin) -> Result<u32, Stop> {
        let mut item = Item::BLANK;
        item.shape = shape;
        item.text = self.add_text(bytes)?;
        item.text_length = bytes.len() as u32;
        item.origin = origin;
        self.add(item)
    }

    pub fn sequence(&mut self, shape: Shape, origin: Origin) -> Result<u32, Stop> {
        let mut item = Item::BLANK;
        item.shape = shape;
        item.origin = origin;
        self.add(item)
    }

    pub fn push(&mut self, parent: u32, child: u32) {
        let p = parent as usize;
        self.items[child as usize].next = NONE;
        if self.items[p].last == NONE {
            self.items[p].first = child;
        } else {
            let l = self.items[p].last as usize;
            self.items[l].next = child;
        }
        self.items[p].last = child;
        self.items[p].count += 1;
    }

    pub fn duplicate(&mut self, index: u32) -> Result<u32, Stop> {
        let mut item = self.items[index as usize];
        item.first = NONE;
        item.last = NONE;
        item.count = 0;
        item.next = NONE;
        let copy = self.add(item)?;
        let mut c = self.items[index as usize].first;
        while c != NONE {
            let d = self.duplicate(c)?;
            self.push(copy, d);
            c = self.items[c as usize].next;
        }
        Ok(copy)
    }

    pub fn set_layer(&mut self, index: u32, layer: u16) {
        self.items[index as usize].origin.layer = layer;
        let mut c = self.items[index as usize].first;
        while c != NONE {
            self.set_layer(c, layer);
            c = self.items[c as usize].next;
        }
    }

    pub fn get(&self, index: u32) -> Item {
        self.items[index as usize]
    }

    pub fn shape(&self, index: u32) -> Shape {
        self.items[index as usize].shape
    }

    pub fn origin(&self, index: u32) -> Origin {
        self.items[index as usize].origin
    }

    pub fn first(&self, index: u32) -> u32 {
        self.items[index as usize].first
    }

    pub fn next(&self, index: u32) -> u32 {
        self.items[index as usize].next
    }

    pub fn count(&self, index: u32) -> u32 {
        self.items[index as usize].count
    }

    pub fn child(&self, index: u32, n: u32) -> u32 {
        let mut c = self.items[index as usize].first;
        let mut i = 0;
        while c != NONE && i < n {
            c = self.items[c as usize].next;
            i += 1;
        }
        c
    }

    pub fn text(&self, index: u32) -> &[u8] {
        let item = &self.items[index as usize];
        let at = item.text as usize;
        &self.text[at..at + item.text_length as usize]
    }

    pub fn is(&self, index: u32, word: &[u8]) -> bool {
        if index == NONE {
            return false;
        }
        let s = self.items[index as usize].shape;
        (s == Shape::Symbol || s == Shape::Keyword) && self.text(index) == word
    }

    pub fn head(&self, index: u32) -> &[u8] {
        if index == NONE || self.shape(index) != Shape::List {
            return b"";
        }
        let h = self.first(index);
        if h == NONE || self.shape(h) != Shape::Symbol {
            return b"";
        }
        self.text(h)
    }

    pub fn lookup(&self, map: u32, key: &[u8]) -> u32 {
        if map == NONE || self.shape(map) != Shape::Map {
            return NONE;
        }
        let mut k = self.first(map);
        while k != NONE {
            let v = self.next(k);
            if v == NONE {
                return NONE;
            }
            if self.is(k, key) {
                return v;
            }
            k = self.next(v);
        }
        NONE
    }

    pub fn key(&self, map: u32, key: &[u8]) -> u32 {
        let mut k = self.first(map);
        while k != NONE {
            let v = self.next(k);
            if self.is(k, key) {
                return k;
            }
            if v == NONE {
                return NONE;
            }
            k = self.next(v);
        }
        NONE
    }

    pub fn splice_after(&mut self, at: u32, item: u32) {
        let old = self.items[at as usize].next;
        let after = if old == NONE {
            NONE
        } else {
            self.items[old as usize].next
        };
        self.items[item as usize].next = after;
        self.items[at as usize].next = item;
    }

    pub fn relink(&mut self, parent: u32) {
        let mut c = self.items[parent as usize].first;
        let mut last = NONE;
        let mut n = 0;
        while c != NONE {
            last = c;
            n += 1;
            c = self.items[c as usize].next;
        }
        self.items[parent as usize].last = last;
        self.items[parent as usize].count = n;
    }

    pub fn put(&mut self, map: u32, key: u32, value: u32) {
        let mut k = self.first(map);
        while k != NONE {
            let v = self.next(k);
            if v == NONE {
                break;
            }
            if self.shape(k) == self.shape(key) && self.text(k) == self.text(key) {
                let after = self.next(v);
                self.items[value as usize].next = after;
                self.items[k as usize].next = value;
                if self.items[map as usize].last == v {
                    self.items[map as usize].last = value;
                }
                return;
            }
            k = self.next(v);
        }
        self.push(map, key);
        self.push(map, value);
    }

    pub fn same(&self, a: u32, b: u32) -> bool {
        let x = self.get(a);
        let y = self.get(b);
        if x.shape != y.shape || x.count != y.count {
            return false;
        }
        match x.shape {
            Shape::Integer | Shape::Boolean => x.value == y.value && x.negative == y.negative,
            Shape::Text | Shape::Symbol | Shape::Keyword => self.text(a) == self.text(b),
            Shape::List | Shape::Vector | Shape::Map => {
                let mut i = x.first;
                let mut j = y.first;
                while i != NONE && j != NONE {
                    if !self.same(i, j) {
                        return false;
                    }
                    i = self.next(i);
                    j = self.next(j);
                }
                true
            }
        }
    }

    pub fn has_list(&self, index: u32) -> bool {
        if index == NONE {
            return false;
        }
        if self.shape(index) == Shape::List {
            return true;
        }
        let mut c = self.first(index);
        while c != NONE {
            if self.has_list(c) {
                return true;
            }
            c = self.next(c);
        }
        false
    }
}
