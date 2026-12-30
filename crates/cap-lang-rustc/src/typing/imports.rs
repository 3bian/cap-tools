// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;
use cap_common::text::text_buf::TextBuf;

use crate::parser::subset::{is_asm, is_offset_of};
use crate::problem::Problem;
use crate::scope::item::Item;
use crate::tys::{TYPE, UNKNOWN, put};

use super::{NAME, Typing, last_dot};

impl Typing {
    fn block_clash(&mut self, name: &[u8], full: &[u8]) -> Result<bool, Problem> {
        if name.is_empty() || name.len() + 2 > NAME {
            return Ok(false);
        }
        if self.marked(b"d/", name)? {
            return Ok(true);
        }
        let mut key = [0u8; NAME];
        key[..2].copy_from_slice(b"L/");
        key[2..2 + name.len()].copy_from_slice(name);
        let e = self.scope.item(&mut self.system, &key[..2 + name.len()])?;
        if e.item != Item::Value {
            return Ok(false);
        }
        let m = self.text(e.ty);
        Ok(m.get() != full)
    }

    pub(super) fn block_renames(&mut self, form: u32) -> Result<(), Problem> {
        let path = self.child(form, 1)?;
        let list = self.next(path)?;
        if list == NO_NODE || self.node(list)?.kind != Kind::List {
            return Ok(());
        }
        let mut full = [0u8; 512];
        let fl = self.import_path(path, &mut full)?;
        let mut item = self.node(list)?.first;
        while item != NO_NODE {
            let mut t = [0u8; NAME];
            let l = self.word(item, &mut t)?;
            let next = self.next(item)?;
            let mut a = [0u8; NAME];
            let al = self.word(next, &mut a)?;
            if &a[..al] == b":as" {
                let alias = self.next(next)?;
                item = self.next(alias)?;
                continue;
            }
            if self.block_clash(&t[..l], &full[..fl])? {
                let at = self.renames_length;
                let need = l + 1 + fl + 1 + l + 1;
                if at + need > self.renames.len() {
                    return Err(Problem::Full);
                }
                let mut w = TextBuf::new(&mut self.renames[at..]);
                put(&mut w, &t[..l]);
                put(&mut w, b" ");
                put(&mut w, &full[..fl]);
                put(&mut w, b".");
                put(&mut w, &t[..l]);
                put(&mut w, b"\n");
                self.renames_length = at + w.len();
            }
            item = next;
        }
        Ok(())
    }

    pub(super) fn follow_reexport(
        &mut self,
        full: &[u8],
        out: &mut [u8; NAME],
    ) -> Result<usize, Problem> {
        if full.is_empty() || full.len() > NAME {
            return Ok(0);
        }
        let mut cl = full.len();
        out[..cl].copy_from_slice(full);
        let mut moved = false;
        let mut hops = 0;
        while hops < 8 && 3 + cl <= NAME {
            let mut rk = [0u8; NAME];
            rk[..3].copy_from_slice(b"rx/");
            rk[3..3 + cl].copy_from_slice(&out[..cl]);
            let re = self.scope.item(&mut self.system, &rk[..3 + cl])?;
            if re.item != Item::Value || re.ty == UNKNOWN {
                break;
            }
            let tx = self.text(re.ty);
            if tx.length == 0 || tx.length > NAME || tx.get() == &out[..cl] {
                break;
            }
            out[..tx.length].copy_from_slice(tx.get());
            cl = tx.length;
            moved = true;
            hops += 1;
        }
        Ok(if moved { cl } else { 0 })
    }

    fn foreign(&mut self, word: &[u8], out: &mut [u8; NAME]) -> Result<usize, Problem> {
        if word.is_empty()
            || word.len() + 2 > NAME
            || word[0] == b':'
            || self.marked(b"l/", word)?
            || self.marked(b"d/", word)?
        {
            return Ok(0);
        }
        let mut key = [0u8; NAME];
        key[..2].copy_from_slice(b"o/");
        key[2..2 + word.len()].copy_from_slice(word);
        let e = self.scope.item(&mut self.system, &key[..2 + word.len()])?;
        let w = self.scope.item(&mut self.system, word)?;
        let typeish = w.item == Item::Record
            || w.item == Item::Variant
            || w.item == Item::Enum
            || w.item == Item::Alias;
        let imported = e.extra == 1 && w.item == Item::None;
        if e.item != Item::Value || e.ty == UNKNOWN || !(typeish || imported) {
            return Ok(0);
        }
        let m = self.text(e.ty);
        let ml = m.length;
        if ml > out.len() {
            return Ok(0);
        }
        out[..ml].copy_from_slice(m.get());
        Ok(ml)
    }

    pub(super) fn hold_import(&mut self, from: u64) -> Result<(), Problem> {
        let since = self.out.since(from);
        if since.is_empty() {
            return Ok(());
        }
        let at = self.imports_length;
        if at + 1 + since.len() > self.imports.len() {
            return Err(Problem::Full);
        }
        self.imports[at] = if self.public_import { b'p' } else { b' ' };
        self.imports[at + 1..at + 1 + since.len()].copy_from_slice(since);
        self.imports_length = at + 1 + since.len();
        self.public_import = false;
        Ok(())
    }

    pub(super) fn hold_qualifying(&mut self) -> Result<(), Problem> {
        let mut i = 0;
        while i < self.qualifying_length {
            let start = i;
            while i < self.qualifying_length && self.qualifying[i] != b'\n' {
                i += 1;
            }
            if i < self.qualifying_length {
                i += 1;
            }
            let len = i - start;
            if len == 0 {
                continue;
            }
            let at = self.imports_length;
            if at + 1 + len > self.imports.len() {
                return Err(Problem::Full);
            }
            self.imports[at] = b' ';
            self.imports[at + 1..at + 1 + len].copy_from_slice(&self.qualifying[start..i]);
            self.imports_length = at + 1 + len;
        }
        Ok(())
    }

    fn import_flag(&mut self, form: u32, key: &[u8]) -> Result<bool, Problem> {
        let mut at = self.child(form, 2)?;
        while at != NO_NODE {
            if self.is_map(at)? && self.flag_true(at, key)? {
                return Ok(true);
            }
            at = self.next(at)?;
        }
        Ok(false)
    }

    pub(super) fn import_form(&mut self, form: u32) -> Result<(), Problem> {
        let path = self.child(form, 1)?;
        let list = self.next(path)?;
        if list == NO_NODE || self.node(list)?.kind != Kind::List {
            return self.copy(form);
        }
        let start = self.out.mark();
        self.write(b"(import ")?;
        let mut full = [0u8; 512];
        let fl = self.import_path(path, &mut full)?;
        self.write(&full[..fl])?;
        let mut skipped = 0;
        let mut written = 0;
        self.public_import = true;
        let block = self.import_flag(form, b":block")?;
        let mut at = list;
        while at != NO_NODE {
            if self.is_map(at)? {
                if self.flag_true(at, b":private")? && !self.has_child_files {
                    self.public_import = false;
                }
            } else if self.node(at)?.kind == Kind::List {
                self.write(b" [")?;
                let mut item = self.node(at)?.first;
                let mut count = 0;
                while item != NO_NODE {
                    let mut t = [0u8; NAME];
                    let l = self.word(item, &mut t)?;
                    let next = self.next(item)?;
                    if &t[..l] == b"self" {
                        let mut a = [0u8; NAME];
                        let al = self.word(next, &mut a)?;
                        let mut u = [0u8; NAME];
                        let ul = if &a[..al] == b":as" {
                            let alias = self.next(next)?;
                            item = self.next(alias)?;
                            self.word(alias, &mut u)?
                        } else {
                            let mut s = fl;
                            while s > 0 && full[s - 1] != b'.' {
                                s -= 1;
                            }
                            let n = if fl - s <= NAME { fl - s } else { 0 };
                            u[..n].copy_from_slice(&full[s..s + n]);
                            item = next;
                            n
                        };
                        if ul > 0 && ul + 2 <= NAME && u[0].is_ascii_lowercase() {
                            let module = self.tys.intern(&mut self.system, &full[..fl])?;
                            let mut key = [0u8; NAME];
                            key[..2].copy_from_slice(b"u/");
                            key[2..2 + ul].copy_from_slice(&u[..ul]);
                            self.scope.define(
                                &mut self.system,
                                &key[..2 + ul],
                                Item::Value,
                                module,
                                0,
                            )?;
                        }
                        continue;
                    }
                    let mut a = [0u8; NAME];
                    let al = self.word(next, &mut a)?;
                    let (local, local_len, after_item) = if &a[..al] == b":as" {
                        let alias = self.next(next)?;
                        let mut y = [0u8; NAME];
                        let yl = self.word(alias, &mut y)?;
                        (y, yl, self.next(alias)?)
                    } else {
                        (t, l, next)
                    };
                    let orig_len =
                        if l > 1 && t[l - 1] == b'_' && crate::parser::is_escaped_head(&t[..l - 1])
                        {
                            l - 1
                        } else {
                            l
                        };
                    let unesc_local = if local_len > 1
                        && local[local_len - 1] == b'_'
                        && crate::parser::is_escaped_head(&local[..local_len - 1])
                    {
                        local_len - 1
                    } else {
                        local_len
                    };
                    let mut mod_cand = [0u8; 512];
                    let mod_cand_len = if fl + 1 + orig_len <= mod_cand.len() {
                        mod_cand[..fl].copy_from_slice(&full[..fl]);
                        mod_cand[fl] = b'.';
                        mod_cand[fl + 1..fl + 1 + orig_len].copy_from_slice(&t[..orig_len]);
                        fl + 1 + orig_len
                    } else {
                        0
                    };
                    let is_mod = local_len > 0
                        && local[0].is_ascii_lowercase()
                        && (self.marked(b"p/", &local[..local_len])?
                            || (unesc_local != local_len
                                && self.marked(b"p/", &local[..unesc_local])?)
                            || (mod_cand_len > 0
                                && self.marked(b"m/", &mod_cand[..mod_cand_len])?));
                    if is_mod && mod_cand_len > 0 {
                        let module = self
                            .tys
                            .intern(&mut self.system, &mod_cand[..mod_cand_len])?;
                        let mut key = [0u8; NAME];
                        key[..2].copy_from_slice(b"u/");
                        key[2..2 + unesc_local].copy_from_slice(&local[..unesc_local]);
                        self.scope.define(
                            &mut self.system,
                            &key[..2 + unesc_local],
                            Item::Value,
                            module,
                            0,
                        )?;
                        let mut rx = [0u8; NAME];
                        let also_item = self
                            .scope
                            .item(&mut self.system, &mod_cand[..mod_cand_len])?
                            .item
                            != Item::None
                            || self.follow_reexport(&mod_cand[..mod_cand_len], &mut rx)? > 0;
                        if !also_item {
                            skipped += 1;
                            item = after_item;
                            continue;
                        }
                    }
                    if &a[..al] != b":as" && fl + 1 + l <= full.len() {
                        let mut m = [0u8; 512];
                        m[..fl].copy_from_slice(&full[..fl]);
                        m[fl] = b'.';
                        m[fl + 1..fl + 1 + l].copy_from_slice(&t[..l]);
                        let p = &m[..fl + 1 + l];
                        if (p.starts_with(b"core.") || p.starts_with(b"std."))
                            && (is_asm(p) || is_offset_of(p))
                        {
                            skipped += 1;
                            item = next;
                            continue;
                        }
                    }
                    if count > 0 {
                        self.write(b" ")?;
                    }
                    self.copy(item)?;
                    count += 1;
                    written += 1;
                    if block && &a[..al] != b":as" && self.block_clash(&t[..l], &full[..fl])? {
                        self.write(b" :as ")?;
                        self.write(&full[..fl])?;
                        self.write(b".")?;
                        self.write(&t[..l])?;
                        item = next;
                        continue;
                    }
                    let mut a = [0u8; NAME];
                    let al = self.word(next, &mut a)?;
                    if &a[..al] == b":as" {
                        let alias = self.next(next)?;
                        let mut y = [0u8; NAME];
                        let yl = self.word(alias, &mut y)?;
                        self.mark_name(b"l/", &y[..yl])?;
                    } else if l > 0 && t[0] != b':' && l + 2 <= NAME {
                        let module = self.tys.intern(&mut self.system, &full[..fl])?;
                        let mut key = [0u8; NAME];
                        key[..2].copy_from_slice(b"l/");
                        key[2..2 + l].copy_from_slice(&t[..l]);
                        self.scope.define(
                            &mut self.system,
                            &key[..2 + l],
                            Item::Value,
                            module,
                            0,
                        )?;
                    }
                    item = next;
                }
                self.write(b"]")?;
            } else {
                self.write(b" ")?;
                self.copy(at)?;
            }
            at = self.next(at)?;
        }
        if skipped > 0 && written == 0 {
            self.out.truncate(start);
            return Ok(());
        }
        self.write(b")")
    }

    fn import_path(&mut self, path: u32, full: &mut [u8; 512]) -> Result<usize, Problem> {
        let mut t = [0u8; NAME];
        let l = self.word(path, &mut t)?;
        let out_len = if let Some(ol) = self.resolved_path(&t[..l], full) {
            ol
        } else {
            let mut first_end = 0;
            while first_end < l && t[first_end] != b'.' {
                first_end += 1;
            }
            if first_end > 0 && first_end + 2 <= NAME {
                let key = self.key(b"u/", &t[..first_end]);
                let e = self.scope.item(&mut self.system, &key.0[..key.1])?;
                if e.item == Item::Value && e.ty != UNKNOWN {
                    let m = self.text(e.ty);
                    let tail = &t[first_end..l];
                    if m.length + tail.len() <= full.len() {
                        full[..m.length].copy_from_slice(m.get());
                        full[m.length..m.length + tail.len()].copy_from_slice(tail);
                        m.length + tail.len()
                    } else {
                        full[..l].copy_from_slice(&t[..l]);
                        l
                    }
                } else {
                    full[..l].copy_from_slice(&t[..l]);
                    l
                }
            } else {
                full[..l].copy_from_slice(&t[..l]);
                l
            }
        };
        let mut rx = [0u8; NAME];
        let rl = self.follow_reexport(&full[..out_len], &mut rx)?;
        if rl > 0 && rl <= full.len() {
            full[..rl].copy_from_slice(&rx[..rl]);
            return Ok(rl);
        }
        Ok(out_len)
    }

    pub(crate) fn import_qualified(&mut self, full: &[u8]) -> Result<(), Problem> {
        if self.dry > 0 {
            return Ok(());
        }
        let mut first = 0;
        while first < full.len() && full[first] != b'.' {
            first += 1;
        }
        let head = &full[..first];
        if head.is_empty()
            || !head[0].is_ascii_lowercase()
            || head == b"crate"
            || head == b"self"
            || head == b"super"
            || head == b"core"
            || head == b"std"
            || head == b"alloc"
            || head == b"rust"
            || self.marked(b"n/", head)?
        {
            return Ok(());
        }
        let mut last = full.len();
        while last > 0 && full[last - 1] != b'.' {
            last -= 1;
        }
        if last < 2 {
            return Ok(());
        }
        let mut before = last - 1;
        while before > 0 && full[before - 1] != b'.' {
            before -= 1;
        }
        let (module_end, item_start, item_end) = if before > 0 && full[before].is_ascii_uppercase()
        {
            (before - 1, before, last - 1)
        } else {
            (last - 1, last, full.len())
        };
        if module_end == 0 || item_end <= item_start {
            return Ok(());
        }
        let module = &full[..module_end];
        let item = &full[item_start..item_end];
        let alias = &full[..item_end];
        self.import_qualified_item(module, item, alias)
    }

    pub(crate) fn import_qualified_item(
        &mut self,
        module: &[u8],
        item: &[u8],
        alias: &[u8],
    ) -> Result<(), Problem> {
        if self.dry > 0 || module.is_empty() || item.is_empty() || alias.is_empty() {
            return Ok(());
        }
        let key = alias;
        if key.len() + 2 > NAME || self.marked(b"q/", key)? {
            return Ok(());
        }
        self.mark_name(b"q/", key)?;
        let at = self.qualifying_length;
        let need = 8 + module.len() + 2 + item.len() + 5 + alias.len() + 3;
        if at + need > self.qualifying.len() {
            return Err(Problem::Full);
        }
        let mut w = TextBuf::new(&mut self.qualifying[at..]);
        put(&mut w, b"(import ");
        put(&mut w, module);
        put(&mut w, b" [");
        put(&mut w, item);
        put(&mut w, b" :as ");
        put(&mut w, alias);
        put(&mut w, b"])\n");
        self.qualifying_length = at + w.len();
        Ok(())
    }

    pub(crate) fn import_system(&mut self) -> Result<(), Problem> {
        if self.dry > 0 || self.marked(b"L/", b"System")? || self.marked(b"q/", b"System")? {
            return Ok(());
        }
        self.mark_name(b"q/", b"System")?;
        let line = b"(import cap_common.system.system [System])\n";
        let at = self.qualifying_length;
        if at + line.len() > self.qualifying.len() {
            return Err(Problem::Full);
        }
        self.qualifying[at..at + line.len()].copy_from_slice(line);
        self.qualifying_length = at + line.len();
        Ok(())
    }

    pub(crate) fn imported_name(
        &mut self,
        name: &[u8],
        out: &mut [u8; NAME],
    ) -> Result<usize, Problem> {
        let l = self.renamed(name, out);
        if l > 0 || name.is_empty() || name.len() + 2 > NAME || name.contains(&b'.') {
            return Ok(l);
        }
        let mut key = [0u8; NAME];
        key[..2].copy_from_slice(b"L/");
        key[2..2 + name.len()].copy_from_slice(name);
        let e = self.scope.item(&mut self.system, &key[..2 + name.len()])?;
        if e.item != Item::Value || e.ty == UNKNOWN {
            let mut i = 0;
            while i < self.globs_length {
                let mut end = i;
                while end < self.globs_length && self.globs[end] != b'\n' {
                    end += 1;
                }
                let mut g = [0u8; NAME];
                let gl = end - i;
                if gl + 1 + name.len() <= NAME {
                    g[..gl].copy_from_slice(&self.globs[i..end]);
                    let l = self.own_item_in(&g[..gl], name, out)?;
                    if l > 0 {
                        return Ok(l);
                    }
                }
                i = end + 1;
            }
            return Ok(0);
        }
        let m = self.text(e.ty);
        let module = m.get();
        let mut g = [0u8; NAME];
        if module.len() > NAME {
            return Ok(0);
        }
        g[..module.len()].copy_from_slice(module);
        key[..2].copy_from_slice(b"A/");
        let a = self.scope.item(&mut self.system, &key[..2 + name.len()])?;
        if a.item == Item::Value && a.ty != UNKNOWN {
            let x = self.text(a.ty);
            let mut original = [0u8; NAME];
            original[..x.length].copy_from_slice(x.get());
            return self.own_item_in(&g[..module.len()], &original[..x.length], out);
        }
        self.own_item_in(&g[..module.len()], name, out)
    }

    pub(super) fn interface_imports(&mut self) -> Result<(), Problem> {
        if self.interface.is_none() {
            return Ok(());
        }
        let mut i = 0;
        while i < self.imports_length {
            let public = self.imports[i] == b'p';
            i += 1;
            let start = i;
            while i < self.imports_length && self.imports[i] != b'\n' {
                i += 1;
            }
            let end = i;
            i += 1;
            let mut line = [0u8; 2048];
            let ll = end - start;
            if ll > line.len() {
                return Err(Problem::Full);
            }
            line[..ll].copy_from_slice(&self.imports[start..end]);
            let mut kept = [0u8; 2048];
            let kl = self.kept_import(&line[..ll], public, &mut kept)?;
            if kl > 0
                && let Some(o) = self.interface.as_mut()
                && o.write(&mut self.system, &kept[..kl]).is_err()
            {
                return Err(Problem::Full);
            }
        }
        Ok(())
    }

    fn kept_import(
        &mut self,
        line: &[u8],
        public: bool,
        out: &mut [u8; 2048],
    ) -> Result<usize, Problem> {
        let mut open = 0;
        while open < line.len() && line[open] != b'[' {
            open += 1;
        }
        if open == line.len() {
            return Ok(0);
        }
        out[..open + 1].copy_from_slice(&line[..open + 1]);
        let mut ol = open + 1;
        let mut count = 0;
        let mut i = open + 1;
        loop {
            while i < line.len() && line[i] == b' ' {
                i += 1;
            }
            if i >= line.len() || line[i] == b']' {
                break;
            }
            let s1 = i;
            while i < line.len() && line[i] != b' ' && line[i] != b']' {
                i += 1;
            }
            let (mut l1, mut l2, mut w2) = (s1, i, i);
            let mut j = i;
            while j < line.len() && line[j] == b' ' {
                j += 1;
            }
            if line.len() >= j + 3 && &line[j..j + 3] == b":as" {
                j += 3;
                while j < line.len() && line[j] == b' ' {
                    j += 1;
                }
                let s2 = j;
                while j < line.len() && line[j] != b' ' && line[j] != b']' {
                    j += 1;
                }
                l1 = s2;
                l2 = j;
                w2 = j;
                i = j;
            }
            let word = &line[l1..l2];
            let mut keep = public || word == b"*";
            if !keep && word.len() + 2 <= NAME {
                let mut key = [0u8; NAME];
                key[..2].copy_from_slice(b"w/");
                key[2..2 + word.len()].copy_from_slice(word);
                keep = self
                    .scope
                    .item(&mut self.system, &key[..2 + word.len()])?
                    .item
                    == Item::Value;
            }
            if keep {
                let w = &line[s1..w2];
                if ol + 1 + w.len() + 3 > out.len() {
                    return Err(Problem::Full);
                }
                if count > 0 {
                    out[ol] = b' ';
                    ol += 1;
                }
                out[ol..ol + w.len()].copy_from_slice(w);
                ol += w.len();
                count += 1;
            }
        }
        if count == 0 {
            return Ok(0);
        }
        out[ol..ol + 3].copy_from_slice(b"])\n");
        Ok(ol + 3)
    }

    pub(super) fn mark_name(&mut self, prefix: &[u8], name: &[u8]) -> Result<(), Problem> {
        if name.is_empty() || name.len() + prefix.len() > NAME {
            return Ok(());
        }
        let mut key = [0u8; NAME];
        key[..prefix.len()].copy_from_slice(prefix);
        key[prefix.len()..prefix.len() + name.len()].copy_from_slice(name);
        self.scope.define(
            &mut self.system,
            &key[..prefix.len() + name.len()],
            Item::Value,
            UNKNOWN,
            0,
        )
    }

    pub(super) fn mark_prefixes(&mut self, index: u32, depth: u32) -> Result<(), Problem> {
        if index == NO_NODE || depth > 200 {
            return Ok(());
        }
        let n = self.node(index)?;
        if n.kind == Kind::Symbol {
            let mut t = [0u8; NAME];
            let l = self.word(index, &mut t)?;
            let mut i = 0;
            while i < l && t[i] != b'.' {
                i += 1;
            }
            if i > 0 && i < l && t[0].is_ascii_lowercase() {
                self.mark_name(b"p/", &t[..i])?;
            }
            return Ok(());
        }
        if n.kind != Kind::List {
            return Ok(());
        }
        let mut at = n.first;
        while at != NO_NODE {
            self.mark_prefixes(at, depth + 1)?;
            at = self.next(at)?;
        }
        Ok(())
    }

    pub(super) fn marked(&mut self, prefix: &[u8], name: &[u8]) -> Result<bool, Problem> {
        if name.is_empty() || name.len() + prefix.len() > NAME {
            return Ok(false);
        }
        let mut key = [0u8; NAME];
        key[..prefix.len()].copy_from_slice(prefix);
        key[prefix.len()..prefix.len() + name.len()].copy_from_slice(name);
        let e = self
            .scope
            .item(&mut self.system, &key[..prefix.len() + name.len()])?;
        Ok(e.item == Item::Value)
    }

    fn own_item_in(
        &mut self,
        module: &[u8],
        name: &[u8],
        out: &mut [u8; NAME],
    ) -> Result<usize, Problem> {
        let mut module = module;
        let ml = self.module_length;
        if ml > 0
            && module.len() > ml + 1
            && module[..ml] == self.module[..ml]
            && module[ml] == b'.'
        {
            module = &module[ml + 1..];
        }
        if module.is_empty() || module.len() + 1 + name.len() > NAME {
            return Ok(0);
        }
        let mut c = [0u8; NAME];
        c[..module.len()].copy_from_slice(module);
        c[module.len()] = b'.';
        c[module.len() + 1..module.len() + 1 + name.len()].copy_from_slice(name);
        let cl = module.len() + 1 + name.len();
        if !self.marked(b"d/", &c[..cl])? {
            return Ok(0);
        }
        out[..cl].copy_from_slice(&c[..cl]);
        Ok(cl)
    }

    pub(super) fn own_path(&mut self, name: &[u8], out: &mut [u8; NAME]) -> Result<usize, Problem> {
        let mut base = [0u8; NAME];
        let mut bl = self.here_length;
        base[..bl].copy_from_slice(&self.here[..bl]);
        let mut rest = name;
        let mut relative = false;
        loop {
            if rest.starts_with(b"self.") {
                rest = &rest[5..];
                relative = true;
            } else if rest.starts_with(b"super.") {
                rest = &rest[6..];
                relative = true;
                bl = match last_dot(&base[..bl]) {
                    Some(d) => d,
                    None => 0,
                };
            } else if rest.starts_with(b"crate.") && self.crate_length == 0 {
                rest = &rest[6..];
                relative = true;
                bl = 0;
            } else {
                break;
            }
        }
        if (bl == 0 && !relative) || rest.is_empty() || bl + 1 + rest.len() > NAME {
            return Ok(0);
        }
        let mut l = 0;
        if bl > 0 {
            out[..bl].copy_from_slice(&base[..bl]);
            out[bl] = b'.';
            l = bl + 1;
        }
        out[l..l + rest.len()].copy_from_slice(rest);
        l += rest.len();
        let mut c = [0u8; NAME];
        c[..l].copy_from_slice(&out[..l]);
        if self.marked(b"d/", &c[..l])? {
            return Ok(l);
        }
        match last_dot(&c[..l]) {
            Some(d) => {
                let e = &c[..d];
                let last = match last_dot(e) {
                    Some(k) => k + 1,
                    None => 0,
                };
                if e[last].is_ascii_uppercase() && self.marked(b"d/", e)? {
                    Ok(l)
                } else {
                    Ok(0)
                }
            }
            None => Ok(0),
        }
    }

    pub(super) fn own_prefix(&self, name: &[u8]) -> usize {
        let ml = self.module_length;
        if ml > 0
            && name.len() > ml + 1
            && name[..ml] == self.module[..ml]
            && name[ml] == b'.'
            && !name[ml + 1..].contains(&b'.')
        {
            ml + 1
        } else {
            0
        }
    }

    pub fn qualified(&mut self, text: &[u8], out: &mut [u8; TYPE]) -> Result<usize, Problem> {
        let mut ol = 0;
        let mut i = 0;
        while i < text.len() {
            if b"()[] ,{}".contains(&text[i]) {
                if ol >= TYPE {
                    return Err(Problem::Full);
                }
                out[ol] = text[i];
                ol += 1;
                i += 1;
                continue;
            }
            let start = i;
            while i < text.len() && !b"()[] ,{}".contains(&text[i]) {
                i += 1;
            }
            let own = self.own_prefix(&text[start..i]);
            let mut word = &text[start + own..i];
            let short = if own == 0 && word.contains(&b'.') && word[0].is_ascii_lowercase() {
                self.unqualified(word)?
            } else {
                UNKNOWN
            };
            let s = self.text(short);
            if short != UNKNOWN {
                word = s.get();
            }
            let mut module = [0u8; NAME];
            let ml = self.foreign(word, &mut module)?;
            if ml > 0 {
                if ol + ml + 1 + word.len() > TYPE {
                    return Err(Problem::Full);
                }
                out[ol..ol + ml].copy_from_slice(&module[..ml]);
                out[ol + ml] = b'.';
                out[ol + ml + 1..ol + ml + 1 + word.len()].copy_from_slice(word);
                if self.dry == 0 && ml + 1 + word.len() <= NAME {
                    let mut full = [0u8; NAME];
                    full[..ml].copy_from_slice(&module[..ml]);
                    full[ml] = b'.';
                    full[ml + 1..ml + 1 + word.len()].copy_from_slice(word);
                    self.import_qualified(&full[..ml + 1 + word.len()])?;
                }
                ol += ml + 1 + word.len();
            } else if !word.is_empty()
                && word[0].is_ascii_uppercase()
                && !word.contains(&b'.')
                && word.len() + 3 <= NAME
                && !self.marked(b"l/", word)?
                && !self.marked(b"d/", word)?
            {
                let mut key = [0u8; NAME];
                key[..3].copy_from_slice(b"oa/");
                key[3..3 + word.len()].copy_from_slice(word);
                let oa = self.scope.item(&mut self.system, &key[..3 + word.len()])?;
                if oa.item == Item::Value && oa.ty != UNKNOWN {
                    let target = self.text(oa.ty);
                    if ol + target.length > TYPE {
                        return Err(Problem::Full);
                    }
                    out[ol..ol + target.length].copy_from_slice(target.get());
                    ol += target.length;
                    if self.dry == 0 && target.length <= NAME {
                        let mut full = [0u8; NAME];
                        full[..target.length].copy_from_slice(target.get());
                        self.import_qualified(&full[..target.length])?;
                    }
                } else {
                    if ol + word.len() > TYPE {
                        return Err(Problem::Full);
                    }
                    out[ol..ol + word.len()].copy_from_slice(word);
                    ol += word.len();
                }
            } else {
                if ol + word.len() > TYPE {
                    return Err(Problem::Full);
                }
                out[ol..ol + word.len()].copy_from_slice(word);
                ol += word.len();
            }
        }
        Ok(ol)
    }

    pub(super) fn qualify_method_type(
        &mut self,
        t: &[u8],
        out: &mut [u8; NAME],
    ) -> Result<usize, Problem> {
        let mut module = [0u8; NAME];
        let ml = self.foreign(t, &mut module)?;
        if ml == 0 || ml + 1 + t.len() > NAME {
            return Ok(0);
        }
        out[..ml].copy_from_slice(&module[..ml]);
        out[ml] = b'.';
        out[ml + 1..ml + 1 + t.len()].copy_from_slice(t);
        let ql = ml + 1 + t.len();
        if self.dry == 0 && !self.marked(b"q/", &out[..ql])? {
            self.mark_name(b"q/", &out[..ql])?;
            let at = self.qualifying_length;
            let need = 8 + ml + 2 + t.len() + 5 + ql + 3;
            if at + need > self.qualifying.len() {
                return Err(Problem::Full);
            }
            let mut w = TextBuf::new(&mut self.qualifying[at..]);
            put(&mut w, b"(import ");
            put(&mut w, &module[..ml]);
            put(&mut w, b" [");
            put(&mut w, t);
            put(&mut w, b" :as ");
            put(&mut w, &out[..ql]);
            put(&mut w, b"])\n");
            self.qualifying_length = at + w.len();
        }
        Ok(ql)
    }

    fn renamed(&self, name: &[u8], out: &mut [u8; NAME]) -> usize {
        let r = &self.renames[..self.renames_length];
        let mut i = 0;
        while i < r.len() {
            let mut sp = i;
            while sp < r.len() && r[sp] != b' ' {
                sp += 1;
            }
            let mut end = sp;
            while end < r.len() && r[end] != b'\n' {
                end += 1;
            }
            if &r[i..sp] == name && end - sp - 1 <= NAME {
                let l = end - sp - 1;
                out[..l].copy_from_slice(&r[sp + 1..end]);
                return l;
            }
            i = end + 1;
        }
        0
    }

    pub(super) fn resolved_in_module(
        module: &[u8],
        t: &[u8],
        out: &mut [u8; 512],
    ) -> Option<usize> {
        if module.is_empty() {
            return None;
        }
        let mut crate_length = 0;
        while crate_length < module.len() && module[crate_length] != b'.' {
            crate_length += 1;
        }
        if crate_length == 0 {
            return None;
        }
        resolve_path_in(module, crate_length, t, out)
    }

    pub fn resolved_path(&self, t: &[u8], out: &mut [u8; 512]) -> Option<usize> {
        if self.crate_length == 0 {
            return None;
        }
        resolve_path_in(
            &self.module[..self.module_length],
            self.crate_length,
            t,
            out,
        )
    }

    pub(super) fn set_mark(&mut self, prefix: &[u8], name: &[u8]) -> Result<(), Problem> {
        if name.is_empty() || name.len() + prefix.len() > NAME {
            return Ok(());
        }
        let mut key = [0u8; NAME];
        key[..prefix.len()].copy_from_slice(prefix);
        key[prefix.len()..prefix.len() + name.len()].copy_from_slice(name);
        self.scope.define(
            &mut self.system,
            &key[..prefix.len() + name.len()],
            Item::Value,
            0,
            0,
        )
    }

    pub fn split_uses(
        &mut self,
        index: u32,
        lo: &[u8],
        hi: &[u8],
        depth: u32,
    ) -> Result<bool, Problem> {
        if index == NO_NODE || depth > 200 {
            return Ok(true);
        }
        let n = self.node(index)?;
        let mut w = [0u8; NAME];
        if n.kind == Kind::Symbol {
            let wl = self.word(index, &mut w)?;
            return Ok(&w[..wl] != lo && &w[..wl] != hi);
        }
        if n.kind != Kind::List {
            return Ok(true);
        }
        let hl = self.head(index, &mut w)?;
        if &w[..hl] == b"index" {
            let a = self.child(index, 1)?;
            let i = self.next(a)?;
            let mut x = [0u8; NAME];
            let xl = if self.node(a)?.kind == Kind::Symbol {
                self.word(a, &mut x)?
            } else {
                0
            };
            if &x[..xl] == hi {
                let mut z = [0u8; NAME];
                let zl = self.word(i, &mut z)?;
                return Ok(&z[..zl] == b"0" && self.next(i)? == NO_NODE);
            }
            if &x[..xl] == lo {
                return self.split_uses(i, lo, hi, depth + 1);
            }
        }
        let mut at = n.first;
        while at != NO_NODE {
            if !self.split_uses(at, lo, hi, depth + 1)? {
                return Ok(false);
            }
            at = self.next(at)?;
        }
        Ok(true)
    }

    pub(crate) fn through_module(
        &mut self,
        name: &[u8],
        out: &mut [u8; NAME],
    ) -> Result<usize, Problem> {
        self.through_foreign = false;
        let l = name.len();
        let mut i = 0;
        while i < l && name[i] != b'.' {
            i += 1;
        }
        if i == 0 || i == l || i + 2 > NAME {
            return Ok(0);
        }
        let first = &name[..i];
        if first == b"crate" || first == b"self" || first == b"super" {
            let mut full = [0u8; 512];
            if let Some(fl) = self.resolved_path(name, &mut full) {
                let ml = self.module_length;
                let own =
                    ml > 0 && fl > ml + 1 && full[..ml] == self.module[..ml] && full[ml] == b'.';
                let from = if own { ml + 1 } else { 0 };
                if fl - from <= NAME {
                    out[..fl - from].copy_from_slice(&full[from..fl]);
                    self.through_foreign = !own;
                    return Ok(fl - from);
                }
            }
            return Ok(0);
        }
        let mut key = [0u8; NAME];
        key[..2].copy_from_slice(b"u/");
        key[2..2 + i].copy_from_slice(&name[..i]);
        let e = self.scope.item(&mut self.system, &key[..2 + i])?;
        if e.item != Item::Value || e.ty == UNKNOWN {
            return Ok(0);
        }
        let m = self.text(e.ty);
        let ml = m.length;
        if ml + l - i > NAME {
            return Ok(0);
        }
        out[..ml].copy_from_slice(m.get());
        out[ml..ml + l - i].copy_from_slice(&name[i..]);
        self.through_foreign = true;
        Ok(ml + l - i)
    }

    pub(super) fn top_import(&mut self, form: u32, path: u32) -> Result<(), Problem> {
        let block = self.import_flag(form, b":block")?;
        let list = self.next(path)?;
        if list == NO_NODE || self.node(list)?.kind != Kind::List {
            return Ok(());
        }
        let mut full = [0u8; 512];
        let fl = self.import_path(path, &mut full)?;
        let module = self.tys.intern(&mut self.system, &full[..fl])?;
        let mut item = self.node(list)?.first;
        while item != NO_NODE {
            let mut t = [0u8; NAME];
            let l = self.word(item, &mut t)?;
            let next = self.next(item)?;
            let mut a = [0u8; NAME];
            let al = self.word(next, &mut a)?;
            let (name, nl, after) = if &a[..al] == b":as" {
                let alias = self.next(next)?;
                let mut y = [0u8; NAME];
                let yl = self.word(alias, &mut y)?;
                (y, yl, self.next(alias)?)
            } else {
                (t, l, next)
            };
            if &name[..nl] == b"*" {
                let at = self.globs_length;
                if at + fl < self.globs.len() {
                    self.globs[at..at + fl].copy_from_slice(&full[..fl]);
                    self.globs[at + fl] = b'\n';
                    self.globs_length = at + fl + 1;
                }
            } else if nl > 0 && nl + 2 <= NAME {
                let mut key = [0u8; NAME];
                key[..2].copy_from_slice(b"L/");
                key[2..2 + nl].copy_from_slice(&name[..nl]);
                if !block || self.scope.item(&mut self.system, &key[..2 + nl])?.item == Item::None {
                    self.scope
                        .define(&mut self.system, &key[..2 + nl], Item::Value, module, 0)?;
                }
                if nl != l || name[..nl] != t[..l] {
                    key[..2].copy_from_slice(b"A/");
                    let x = self.tys.intern(&mut self.system, &t[..l])?;
                    self.scope
                        .define(&mut self.system, &key[..2 + nl], Item::Value, x, 0)?;
                    if 2 + fl + 1 + l <= NAME {
                        let mut r = [0u8; NAME];
                        r[..2].copy_from_slice(b"R/");
                        r[2..2 + fl].copy_from_slice(&full[..fl]);
                        r[2 + fl] = b'.';
                        r[3 + fl..3 + fl + l].copy_from_slice(&t[..l]);
                        let y = self.tys.intern(&mut self.system, &name[..nl])?;
                        self.scope
                            .define(&mut self.system, &r[..3 + fl + l], Item::Value, y, 0)?;
                    }
                }
                if fl + 1 + l <= NAME {
                    let mut src = [0u8; NAME];
                    src[..fl].copy_from_slice(&full[..fl]);
                    src[fl] = b'.';
                    src[fl + 1..fl + 1 + l].copy_from_slice(&t[..l]);
                    let mut target = [0u8; NAME];
                    let tl = self.follow_reexport(&src[..fl + 1 + l], &mut target)?;
                    if tl > 0 && 2 + tl <= NAME {
                        let mut r = [0u8; NAME];
                        r[..2].copy_from_slice(b"R/");
                        r[2..2 + tl].copy_from_slice(&target[..tl]);
                        let y = self.tys.intern(&mut self.system, &name[..nl])?;
                        self.scope
                            .define(&mut self.system, &r[..2 + tl], Item::Value, y, 0)?;
                    }
                }
            }
            item = after;
        }
        Ok(())
    }

    pub(super) fn words_used(&mut self, from: u64) -> Result<(), Problem> {
        let mut text = [0u8; 4096];
        let since = self.out.since(from);
        let n = if since.len() > text.len() {
            text.len()
        } else {
            since.len()
        };
        text[..n].copy_from_slice(&since[..n]);
        let mut i = 0;
        while i < n {
            while i < n && b"()[]{} ,\n\"".contains(&text[i]) {
                i += 1;
            }
            let start = i;
            while i < n && !b"()[]{} ,\n\"".contains(&text[i]) {
                i += 1;
            }
            let l = i - start;
            if l > 0 && l + 2 <= NAME && text[start] != b':' && !text[start].is_ascii_digit() {
                let mut key = [0u8; NAME];
                key[..2].copy_from_slice(b"w/");
                key[2..2 + l].copy_from_slice(&text[start..i]);
                self.scope
                    .define(&mut self.system, &key[..2 + l], Item::Value, UNKNOWN, 0)?;
            }
        }
        Ok(())
    }
}

fn resolve_path_in(
    module: &[u8],
    crate_length: usize,
    t: &[u8],
    out: &mut [u8; 512],
) -> Option<usize> {
    let l = t.len();
    if crate_length == 0 || l == 0 || module.len() > out.len() {
        return None;
    }
    let first_end = {
        let mut i = 0;
        while i < l && t[i] != b'.' {
            i += 1;
        }
        i
    };
    let first = &t[..first_end];
    if first != b"crate" && first != b"self" && first != b"super" {
        return None;
    }
    let mut rest = if first_end < l { first_end + 1 } else { l };
    let mut ol = if first == b"crate" {
        crate_length
    } else {
        module.len()
    };
    out[..ol].copy_from_slice(&module[..ol]);
    if first == b"self" || first == b"super" {
        let mut at = 0;
        let mut segment = first_end;
        loop {
            let word = &t[at..segment];
            if word == b"super" {
                while ol > crate_length && out[ol - 1] != b'.' {
                    ol -= 1;
                }
                if ol > crate_length {
                    ol -= 1;
                }
            } else if word != b"self" {
                break;
            }
            rest = if segment < l { segment + 1 } else { l };
            if segment >= l {
                break;
            }
            at = segment + 1;
            segment = at;
            while segment < l && t[segment] != b'.' {
                segment += 1;
            }
        }
    }
    if rest < l && ol + 1 + (l - rest) <= out.len() {
        out[ol] = b'.';
        out[ol + 1..ol + 1 + l - rest].copy_from_slice(&t[rest..l]);
        ol += 1 + l - rest;
    }
    Some(ol)
}
