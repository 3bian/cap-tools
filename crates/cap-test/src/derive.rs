// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::ebnf::{Grammar, NONE, PARTS, RULES, Shape};

pub const POOL: usize = 262144;
pub const TEXT: usize = 4096;
pub const SAMPLES: usize = 64;
const UNKNOWN: u32 = u32::MAX;

pub struct Plan {
    pub marks: [bool; PARTS],
    pub drop: u32,
}

impl Plan {
    pub fn new() -> Plan {
        Plan {
            marks: [false; PARTS],
            drop: NONE,
        }
    }

    pub fn mark(&mut self, g: &Grammar, p: u32, target: u32) -> bool {
        if p == target {
            self.marks[p as usize] = true;
            return true;
        }
        let part = g.parts[p as usize];
        if part.shape == Shape::Terminal || part.shape == Shape::Name {
            return false;
        }
        let mut c = part.first;
        while c != NONE {
            if self.mark(g, c, target) {
                self.marks[p as usize] = true;
                return true;
            }
            if part.shape == Shape::Except {
                return false;
            }
            c = g.parts[c as usize].next;
        }
        false
    }
}

pub struct Samples {
    names: [[u8; 32]; SAMPLES],
    name_lengths: [usize; SAMPLES],
    texts: [[u8; 64]; SAMPLES],
    text_lengths: [usize; SAMPLES],
    pub count: usize,
}

impl Samples {
    pub fn new() -> Samples {
        Samples {
            names: [[0; 32]; SAMPLES],
            name_lengths: [0; SAMPLES],
            texts: [[0; 64]; SAMPLES],
            text_lengths: [0; SAMPLES],
            count: 0,
        }
    }

    pub fn add(&mut self, name: &[u8], text: &[u8]) -> bool {
        if self.count == SAMPLES || name.len() > 32 || text.len() > 64 {
            return false;
        }
        self.names[self.count][..name.len()].copy_from_slice(name);
        self.name_lengths[self.count] = name.len();
        self.texts[self.count][..text.len()].copy_from_slice(text);
        self.text_lengths[self.count] = text.len();
        self.count += 1;
        true
    }

    pub fn find(&self, name: &[u8]) -> Option<&[u8]> {
        let mut i = 0;
        while i < self.count {
            if &self.names[i][..self.name_lengths[i]] == name {
                return Some(&self.texts[i][..self.text_lengths[i]]);
            }
            i += 1;
        }
        None
    }
}

pub struct Text {
    pub bytes: [u8; TEXT],
    pub length: usize,
    pub bad: bool,
}

impl Text {
    pub fn new() -> Text {
        Text {
            bytes: [0; TEXT],
            length: 0,
            bad: false,
        }
    }

    pub fn get(&self) -> &[u8] {
        &self.bytes[..self.length]
    }

    pub fn put(&mut self, bytes: &[u8]) {
        if self.length + bytes.len() > TEXT {
            self.bad = true;
            return;
        }
        self.bytes[self.length..self.length + bytes.len()].copy_from_slice(bytes);
        self.length += bytes.len();
    }

    pub fn join(&mut self, bytes: &[u8], separator: &[u8]) {
        if self.length > 0 && !bytes.is_empty() {
            self.put(separator);
        }
        self.put(bytes);
    }
}

pub struct Deriver {
    pool: [u8; POOL],
    used: usize,
    shortest: [(u32, u32); RULES],
    pre: [(u32, u32); RULES],
    post: [(u32, u32); RULES],
    reached: [bool; RULES],
    pub separator: [u8; 8],
    pub separator_length: usize,
}

impl Deriver {
    pub fn new() -> Deriver {
        Deriver {
            pool: [0; POOL],
            used: 0,
            shortest: [(0, UNKNOWN); RULES],
            pre: [(0, 0); RULES],
            post: [(0, 0); RULES],
            reached: [false; RULES],
            separator: [0; 8],
            separator_length: 0,
        }
    }

    fn separator(&self) -> [u8; 8] {
        self.separator
    }

    fn keep(&mut self, bytes: &[u8]) -> Option<(u32, u32)> {
        if self.used + bytes.len() > POOL {
            return None;
        }
        self.pool[self.used..self.used + bytes.len()].copy_from_slice(bytes);
        let at = self.used as u32;
        self.used += bytes.len();
        Some((at, bytes.len() as u32))
    }

    fn pooled(&self, range: (u32, u32)) -> &[u8] {
        &self.pool[range.0 as usize..(range.0 + range.1) as usize]
    }

    pub fn derive(
        &self,
        g: &Grammar,
        samples: &Samples,
        p: u32,
        plan: Option<&Plan>,
        out: &mut Text,
    ) {
        let part = g.parts[p as usize];
        let sep = self.separator();
        let sep = &sep[..self.separator_length];
        match part.shape {
            Shape::Terminal => {
                let dropped = match plan {
                    Some(x) => x.drop == p,
                    None => false,
                };
                if !dropped {
                    out.put(g.text(part.start, part.length));
                }
            }
            Shape::Name => {
                let name = g.text(part.start, part.length);
                match g.find(name) {
                    Some(r) => {
                        if self.shortest[r].1 == UNKNOWN {
                            out.bad = true;
                        } else {
                            out.put(self.pooled(self.shortest[r]));
                        }
                    }
                    None => match samples.find(name) {
                        Some(s) => out.put(s),
                        None => out.bad = true,
                    },
                }
            }
            Shape::Sequence => {
                let mut c = part.first;
                while c != NONE {
                    let mut t = Text::new();
                    self.derive(g, samples, c, plan, &mut t);
                    if t.bad {
                        out.bad = true;
                    }
                    out.join(t.get(), sep);
                    c = g.parts[c as usize].next;
                }
            }
            Shape::Choice => {
                let forced = marked_child(g, p, plan);
                if forced != NONE {
                    self.derive(g, samples, forced, plan, out);
                    return;
                }
                let mut best = Text::new();
                best.bad = true;
                let mut c = part.first;
                while c != NONE {
                    let mut t = Text::new();
                    self.derive(g, samples, c, None, &mut t);
                    if !t.bad && (best.bad || t.length < best.length) {
                        best = t;
                    }
                    c = g.parts[c as usize].next;
                }
                if best.bad {
                    out.bad = true;
                } else {
                    out.put(best.get());
                }
            }
            Shape::Optional | Shape::Repeat => {
                if marked_child(g, p, plan) != NONE {
                    self.derive(g, samples, part.first, plan, out);
                }
            }
            Shape::Except => self.derive(g, samples, part.first, plan, out),
        }
    }

    pub fn run(&mut self, g: &Grammar, samples: &Samples, start: usize) {
        loop {
            let mut changed = false;
            let mut r = 0;
            while r < g.rule_count {
                let mut t = Text::new();
                self.derive(g, samples, g.rules[r].root, None, &mut t);
                if !t.bad
                    && (self.shortest[r].1 == UNKNOWN || (t.length as u32) < self.shortest[r].1)
                    && let Some(k) = self.keep(t.get())
                {
                    self.shortest[r] = k;
                    changed = true;
                }
                r += 1;
            }
            if !changed {
                break;
            }
        }
        let mut queue = [0usize; RULES];
        let mut head = 0;
        let mut tail = 0;
        self.reached[start] = true;
        queue[tail] = start;
        tail += 1;
        while head < tail {
            let q = queue[head];
            head += 1;
            let mut p = 0;
            while p < g.rule_count {
                if !self.reached[p] {
                    let mut pre = Text::new();
                    let mut post = Text::new();
                    if self.find(
                        g,
                        samples,
                        g.rules[q].root,
                        g.rule_name(p),
                        &mut pre,
                        &mut post,
                    ) {
                        let sep = self.separator();
                        let sep = &sep[..self.separator_length];
                        let mut full_pre = Text::new();
                        full_pre.put(self.pooled(self.pre[q]));
                        full_pre.join(pre.get(), sep);
                        let mut full_post = Text::new();
                        full_post.put(post.get());
                        full_post.join(self.pooled(self.post[q]), sep);
                        if let (Some(a), Some(b)) =
                            (self.keep(full_pre.get()), self.keep(full_post.get()))
                        {
                            self.pre[p] = a;
                            self.post[p] = b;
                            self.reached[p] = true;
                            queue[tail] = p;
                            tail += 1;
                        }
                    }
                }
                p += 1;
            }
        }
    }

    fn find(
        &self,
        g: &Grammar,
        samples: &Samples,
        p: u32,
        target: &[u8],
        pre: &mut Text,
        post: &mut Text,
    ) -> bool {
        let part = g.parts[p as usize];
        let sep = self.separator();
        let sep = &sep[..self.separator_length];
        match part.shape {
            Shape::Terminal => false,
            Shape::Name => g.text(part.start, part.length) == target,
            Shape::Choice | Shape::Optional | Shape::Repeat | Shape::Except => {
                let mut c = part.first;
                while c != NONE {
                    if self.find(g, samples, c, target, pre, post) {
                        return true;
                    }
                    if part.shape == Shape::Except {
                        return false;
                    }
                    c = g.parts[c as usize].next;
                }
                false
            }
            Shape::Sequence => {
                let mut c = part.first;
                let mut index = 0;
                while c != NONE {
                    let mut inner_pre = Text::new();
                    let mut inner_post = Text::new();
                    if self.find(g, samples, c, target, &mut inner_pre, &mut inner_post) {
                        let mut k = part.first;
                        let mut i = 0;
                        while i < index {
                            let mut t = Text::new();
                            self.derive(g, samples, k, None, &mut t);
                            pre.join(t.get(), sep);
                            k = g.parts[k as usize].next;
                            i += 1;
                        }
                        pre.join(inner_pre.get(), sep);
                        post.put(inner_post.get());
                        let mut k = g.parts[c as usize].next;
                        while k != NONE {
                            let mut t = Text::new();
                            self.derive(g, samples, k, None, &mut t);
                            post.join(t.get(), sep);
                            k = g.parts[k as usize].next;
                        }
                        return true;
                    }
                    c = g.parts[c as usize].next;
                    index += 1;
                }
                false
            }
        }
    }

    pub fn reached(&self, rule: usize) -> bool {
        self.reached[rule]
    }

    pub fn accept(&self, g: &Grammar, samples: &Samples, rule: usize, target: u32, out: &mut Text) {
        let mut plan = Plan::new();
        plan.mark(g, g.rules[rule].root, target);
        self.around(g, samples, rule, &plan, out)
    }

    pub fn reject(
        &self,
        g: &Grammar,
        samples: &Samples,
        rule: usize,
        target: u32,
        out: &mut Text,
    ) -> bool {
        let part = g.parts[target as usize];
        let drop = match part.shape {
            Shape::Terminal => target,
            Shape::Sequence => {
                let mut last = NONE;
                let mut keyword = NONE;
                let mut c = part.first;
                while c != NONE {
                    let t = g.parts[c as usize];
                    if t.shape == Shape::Terminal {
                        last = c;
                        if g.text(t.start, t.length) != b")" {
                            keyword = c;
                        }
                    }
                    c = t.next;
                }
                if keyword != NONE { keyword } else { last }
            }
            _ => NONE,
        };
        if drop == NONE {
            return false;
        }
        let mut plan = Plan::new();
        plan.mark(g, g.rules[rule].root, target);
        plan.drop = drop;
        self.around(g, samples, rule, &plan, out);
        true
    }

    fn around(&self, g: &Grammar, samples: &Samples, rule: usize, plan: &Plan, out: &mut Text) {
        let sep = self.separator();
        let sep = &sep[..self.separator_length];
        let mut middle = Text::new();
        self.derive(g, samples, g.rules[rule].root, Some(plan), &mut middle);
        if middle.bad {
            out.bad = true;
        }
        if self.reached[rule] {
            out.put(self.pooled(self.pre[rule]));
        }
        out.join(middle.get(), sep);
        if self.reached[rule] {
            out.join(self.pooled(self.post[rule]), sep);
        }
    }
}

fn marked_child(g: &Grammar, p: u32, plan: Option<&Plan>) -> u32 {
    let plan = match plan {
        Some(x) => x,
        None => return NONE,
    };
    if !plan.marks[p as usize] {
        return NONE;
    }
    let mut c = g.parts[p as usize].first;
    while c != NONE {
        if plan.marks[c as usize] {
            return c;
        }
        c = g.parts[c as usize].next;
    }
    NONE
}

pub struct Items {
    pub targets: [u32; 512],
    pub tops: [u32; 512],
    pub subs: [u32; 512],
    pub count: usize,
    pub overflow: bool,
}

impl Items {
    pub fn new() -> Items {
        Items {
            targets: [NONE; 512],
            tops: [0; 512],
            subs: [0; 512],
            count: 0,
            overflow: false,
        }
    }

    fn add(&mut self, target: u32, top: u32, sub: u32) {
        if self.count == 512 {
            self.overflow = true;
            return;
        }
        self.targets[self.count] = target;
        self.tops[self.count] = top;
        self.subs[self.count] = sub;
        self.count += 1;
    }

    pub fn gather(&mut self, g: &Grammar, rule: usize) {
        let root = g.rules[rule].root;
        let mut top = 1;
        if g.parts[root as usize].shape == Shape::Choice {
            let mut alt = g.parts[root as usize].first;
            while alt != NONE {
                self.add(alt, top, 0);
                let mut sub = 0;
                self.nested(g, alt, top, &mut sub);
                alt = g.parts[alt as usize].next;
                top += 1;
            }
        } else {
            self.add(root, 1, 0);
            let mut sub = 0;
            self.nested(g, root, 1, &mut sub);
        }
    }

    fn nested(&mut self, g: &Grammar, p: u32, top: u32, sub: &mut u32) {
        let part = g.parts[p as usize];
        match part.shape {
            Shape::Terminal | Shape::Name => {}
            Shape::Choice => {
                let mut c = part.first;
                while c != NONE {
                    *sub += 1;
                    self.add(c, top, *sub);
                    self.nested(g, c, top, sub);
                    c = g.parts[c as usize].next;
                }
            }
            Shape::Optional | Shape::Repeat => {
                *sub += 1;
                self.add(part.first, top, *sub);
                self.nested(g, part.first, top, sub);
            }
            Shape::Sequence => {
                let mut c = part.first;
                while c != NONE {
                    self.nested(g, c, top, sub);
                    c = g.parts[c as usize].next;
                }
            }
            Shape::Except => self.nested(g, part.first, top, sub),
        }
    }
}
