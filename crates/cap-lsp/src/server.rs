// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! Pure Base Rust CAP LISP Language Server backed by paged `LineIndex` (`COM-006`)
//! and `FormIndex` (`COM-007`) with bounded memory residency (`LSP-001`-`LSP-003`).

use cap_common::lisp::form_index::{FormEntry, FormIndex, FormKind};
use cap_common::lisp::limits::Limits;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::reader::Reader as LispReader;
use cap_common::options::common::VERSION;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::window::input::Input;
use cap_common::window::line_index::LineIndex;
use cap_common_json::emitter::Emitter;
use cap_common_json::frame::{MAX_FRAME, read_frame, write_frame};
use cap_common_json::frame_status::FrameStatus;
use cap_common_json::reader::Reader as JsonReader;

use crate::options::Options;

const MAX_DIAGS: usize = 32;
const MAX_DOCS: usize = 8;
const MAX_URI: usize = 512;
const PAGES: u32 = 4;

#[derive(Clone, Copy)]
struct DiagItem {
    start_line: u32,
    start_col: u32,
    end_line: u32,
    end_col: u32,
    severity: u8,
    code: [u8; 8],
    code_len: usize,
    msg: [u8; 160],
    msg_len: usize,
}

struct OpenDoc {
    active: bool,
    uri: [u8; MAX_URI],
    uri_len: usize,
    file: File,
    line_index: Option<LineIndex>,
    form_index: Option<FormIndex>,
    byte_len: usize,
}

impl DiagItem {
    fn empty() -> DiagItem {
        DiagItem {
            start_line: 0,
            start_col: 0,
            end_line: 0,
            end_col: 1,
            severity: 1,
            code: [0u8; 8],
            code_len: 0,
            msg: [0u8; 160],
            msg_len: 0,
        }
    }

    fn set_code(&mut self, c: &[u8]) {
        let n = if c.len() > 8 { 8 } else { c.len() };
        self.code[..n].copy_from_slice(&c[..n]);
        self.code_len = n;
    }

    fn set_msg(&mut self, m: &[u8]) {
        let n = if m.len() > 160 { 160 } else { m.len() };
        self.msg[..n].copy_from_slice(&m[..n]);
        self.msg_len = n;
    }
}

impl OpenDoc {
    fn close(&mut self, system: &mut System) {
        if let Some(mut li) = self.line_index.take() {
            li.finish(system);
        }
        if let Some(mut fi) = self.form_index.take() {
            fi.finish(system);
        }
        if self.active {
            system.close(self.file);
            self.active = false;
            self.uri_len = 0;
            self.byte_len = 0;
        }
    }

    fn empty() -> OpenDoc {
        OpenDoc {
            active: false,
            uri: [0u8; MAX_URI],
            uri_len: 0,
            file: File::INPUT,
            line_index: None,
            form_index: None,
            byte_len: 0,
        }
    }

    fn load_text(&mut self, system: &mut System, temp_dir: &[u8], uri: &[u8], text: &[u8]) -> bool {
        self.close(system);
        let fd = match system.open(temp_dir, Access::Temporary) {
            Ok(f) => f,
            Err(_) => return false,
        };
        if !text.is_empty() && system.write(fd, text).is_err() {
            system.close(fd);
            return false;
        }
        let li = match LineIndex::from_bytes(system, temp_dir, text, PAGES) {
            Ok(idx) => idx,
            Err(_) => {
                system.close(fd);
                return false;
            }
        };
        let mut input = match Input::new(system, fd, None, PAGES) {
            Ok(i) => i,
            Err(_) => {
                let mut l = li;
                l.finish(system);
                system.close(fd);
                return false;
            }
        };
        let fi = FormIndex::build(system, &mut input, temp_dir).ok();
        input.finish();

        let ulen = if uri.len() > MAX_URI {
            MAX_URI
        } else {
            uri.len()
        };
        self.uri[..ulen].copy_from_slice(&uri[..ulen]);
        self.uri_len = ulen;
        self.file = fd;
        self.line_index = Some(li);
        self.form_index = fi;
        self.byte_len = text.len();
        self.active = true;
        true
    }

    fn uri_slice(&self) -> &[u8] {
        &self.uri[..self.uri_len]
    }
}

/// Run the stdio JSON-RPC Language Server event loop (`LSP-001`-`LSP-004`).
pub fn serve(system: &mut System, o: &Options) -> i32 {
    let mut temp_buf = [0u8; 512];
    let td = o.common.temp_dir(b"/tmp");
    let td_len = if td.len() > 512 { 512 } else { td.len() };
    temp_buf[..td_len].copy_from_slice(&td[..td_len]);
    let temp_dir = &temp_buf[..td_len];

    let mut docs: [OpenDoc; MAX_DOCS] = [
        OpenDoc::empty(),
        OpenDoc::empty(),
        OpenDoc::empty(),
        OpenDoc::empty(),
        OpenDoc::empty(),
        OpenDoc::empty(),
        OpenDoc::empty(),
        OpenDoc::empty(),
    ];

    let mut frame_buf = [0u8; MAX_FRAME];
    let mut out_buf = [0u8; MAX_FRAME];
    let mut text_buf = [0u8; MAX_FRAME];
    let mut uri_buf = [0u8; MAX_URI];
    let mut method_buf = [0u8; 128];
    let mut diags = [DiagItem::empty(); MAX_DIAGS];
    let mut shutdown_seen = false;
    let mut exit_code = 0i32;

    loop {
        let flen = match read_frame(system, File::INPUT, &mut frame_buf) {
            FrameStatus::Ok(n) => n,
            FrameStatus::Eof => break,
            FrameStatus::Malformed => {
                exit_code = 1;
                break;
            }
        };
        let msg = &frame_buf[..flen];
        let reader = JsonReader::new(msg);
        let id_span = reader.find_member(0, b"id");
        let method_len = match reader.find_member(0, b"method") {
            Some(span) => reader
                .decode_string(span.start, &mut method_buf)
                .unwrap_or(0),
            None => 0,
        };
        let method = &method_buf[..method_len];

        if method == b"initialize" {
            let mut em = Emitter::new(&mut out_buf);
            em.begin_object();
            em.string_member(b"jsonrpc", b"2.0");
            if let Some(span) = id_span {
                em.raw_member(b"id", span.slice(msg));
            } else {
                em.null_member(b"id");
            }
            em.key(b"result");
            em.begin_object();
            em.key(b"capabilities");
            em.begin_object();
            em.u64_member(b"textDocumentSync", 1);
            em.bool_member(b"hoverProvider", true);
            em.bool_member(b"definitionProvider", true);
            em.end_object();
            em.key(b"serverInfo");
            em.begin_object();
            em.string_member(b"name", b"cap-lsp");
            em.string_member(b"version", VERSION);
            em.end_object();
            em.end_object();
            em.end_object();
            let _ = write_frame(system, File::OUTPUT, em.as_slice());
        } else if method == b"initialized" {
            // Notification; no response.
        } else if method == b"shutdown" {
            shutdown_seen = true;
            let mut em = Emitter::new(&mut out_buf);
            em.begin_object();
            em.string_member(b"jsonrpc", b"2.0");
            if let Some(span) = id_span {
                em.raw_member(b"id", span.slice(msg));
            } else {
                em.null_member(b"id");
            }
            em.null_member(b"result");
            em.end_object();
            let _ = write_frame(system, File::OUTPUT, em.as_slice());
        } else if method == b"exit" {
            exit_code = if shutdown_seen { 0 } else { 1 };
            break;
        } else if method == b"textDocument/didOpen" {
            if let Some(td_span) = reader.find_path(0, &[b"params", b"textDocument"])
                && let Some(us) = reader.find_member(td_span.start, b"uri")
                && let Some(txs) = reader.find_member(td_span.start, b"text")
                && let Some(ulen) = reader.decode_string(us.start, &mut uri_buf)
                && let Some(tlen) = reader.decode_string(txs.start, &mut text_buf)
            {
                let slot = alloc_doc_slot(&docs, &uri_buf[..ulen]);
                if docs[slot].load_text(system, temp_dir, &uri_buf[..ulen], &text_buf[..tlen]) {
                    let dcount = collect_diagnostics(
                        system,
                        temp_dir,
                        &mut docs[slot],
                        &text_buf[..tlen],
                        &mut diags,
                    );
                    publish_diagnostics(system, &mut out_buf, &uri_buf[..ulen], &diags, dcount);
                }
            }
        } else if method == b"textDocument/didChange" {
            if let Some(ps) = reader.find_member(0, b"params")
                && let Some(us) = reader.find_path(ps.start, &[b"textDocument", b"uri"])
                && let Some(cs) = reader.find_member(ps.start, b"contentChanges")
                && let Some(ulen) = reader.decode_string(us.start, &mut uri_buf)
                && let Some(first) = reader.array_first(cs.start)
                && let Some(txs) = reader.find_member(first.start, b"text")
                && let Some(tlen) = reader.decode_string(txs.start, &mut text_buf)
            {
                let slot = alloc_doc_slot(&docs, &uri_buf[..ulen]);
                if docs[slot].load_text(system, temp_dir, &uri_buf[..ulen], &text_buf[..tlen]) {
                    let dcount = collect_diagnostics(
                        system,
                        temp_dir,
                        &mut docs[slot],
                        &text_buf[..tlen],
                        &mut diags,
                    );
                    publish_diagnostics(system, &mut out_buf, &uri_buf[..ulen], &diags, dcount);
                }
            }
        } else if method == b"textDocument/didClose" {
            if let Some(us) = reader.find_path(0, &[b"params", b"textDocument", b"uri"])
                && let Some(ulen) = reader.decode_string(us.start, &mut uri_buf)
            {
                if let Some(slot) = find_doc(&docs, &uri_buf[..ulen]) {
                    docs[slot].close(system);
                }
                publish_diagnostics(system, &mut out_buf, &uri_buf[..ulen], &diags, 0);
            }
        } else if method == b"textDocument/hover" || method == b"textDocument/definition" {
            let is_hover = method == b"textDocument/hover";
            let mut em = Emitter::new(&mut out_buf);
            em.begin_object();
            em.string_member(b"jsonrpc", b"2.0");
            if let Some(span) = id_span {
                em.raw_member(b"id", span.slice(msg));
            } else {
                em.null_member(b"id");
            }

            let mut handled = false;
            if let Some(ps) = reader.find_member(0, b"params")
                && let Some(us) = reader.find_path(ps.start, &[b"textDocument", b"uri"])
                && let Some(pos_span) = reader.find_member(ps.start, b"position")
                && let Some(ulen) = reader.decode_string(us.start, &mut uri_buf)
                && let Some(ls) = reader.find_member(pos_span.start, b"line")
                && let Some(cs) = reader.find_member(pos_span.start, b"character")
                && let Some(line) = reader.decode_u64(ls.start)
                && let Some(col) = reader.decode_u64(cs.start)
                && let Some(slot) = find_doc(&docs, &uri_buf[..ulen])
            {
                let off_opt = match &mut docs[slot].line_index {
                    Some(li) => li
                        .offset_of_zero(system, line as u32, col as u32)
                        .ok()
                        .flatten(),
                    None => None,
                };
                if let Some(off) = off_opt {
                    let mut sym_buf = [0u8; 128];
                    let slen = word_at_offset(system, &docs[slot], off, &mut sym_buf);
                    if slen > 0
                        && let Some((target_slot, entry)) =
                            lookup_across_docs(system, &mut docs, slot, &sym_buf[..slen])
                    {
                        if is_hover {
                            let mut form_preview = [0u8; 512];
                            let mut plen = 0usize;
                            if let Ok(mut inp) =
                                Input::new(system, docs[target_slot].file, None, PAGES)
                            {
                                let want = if (entry.byte_len as usize) < form_preview.len() {
                                    entry.byte_len as usize
                                } else {
                                    form_preview.len()
                                };
                                if let Ok(got) = FormIndex::read_form_bytes(
                                    system,
                                    &mut inp,
                                    &entry,
                                    &mut form_preview[..want],
                                ) {
                                    plen = got;
                                }
                                inp.finish();
                            }
                            let mut md = [0u8; 768];
                            let mut mp = 0usize;
                            let prefix = b"```lisp\n; ";
                            md[mp..mp + prefix.len()].copy_from_slice(prefix);
                            mp += prefix.len();
                            let kl = form_kind_label(entry.kind);
                            md[mp..mp + kl.len()].copy_from_slice(kl);
                            mp += kl.len();
                            md[mp] = b' ';
                            mp += 1;
                            md[mp..mp + slen].copy_from_slice(&sym_buf[..slen]);
                            mp += slen;
                            md[mp] = b'\n';
                            mp += 1;
                            let take = if plen > md.len() - mp - 6 {
                                md.len() - mp - 6
                            } else {
                                plen
                            };
                            md[mp..mp + take].copy_from_slice(&form_preview[..take]);
                            mp += take;
                            let suffix = b"\n```";
                            md[mp..mp + suffix.len()].copy_from_slice(suffix);
                            mp += suffix.len();

                            em.key(b"result");
                            em.begin_object();
                            em.key(b"contents");
                            em.begin_object();
                            em.string_member(b"kind", b"markdown");
                            em.string_member(b"value", &md[..mp]);
                            em.end_object();
                            em.end_object();
                            handled = true;
                        } else {
                            let (sl, sc) = match &mut docs[target_slot].line_index {
                                Some(li) => li
                                    .line_col_zero(system, entry.byte_offset)
                                    .unwrap_or((0, 0)),
                                None => (0, 0),
                            };
                            let (el, ec) = match &mut docs[target_slot].line_index {
                                Some(li) => li
                                    .line_col_zero(
                                        system,
                                        entry.byte_offset + entry.byte_len as u64,
                                    )
                                    .unwrap_or((sl, sc + 1)),
                                None => (sl, sc + 1),
                            };
                            em.key(b"result");
                            em.begin_object();
                            em.string_member(b"uri", docs[target_slot].uri_slice());
                            em.key(b"range");
                            em.begin_object();
                            em.key(b"start");
                            em.begin_object();
                            em.u64_member(b"line", sl as u64);
                            em.u64_member(b"character", sc as u64);
                            em.end_object();
                            em.key(b"end");
                            em.begin_object();
                            em.u64_member(b"line", el as u64);
                            em.u64_member(b"character", ec as u64);
                            em.end_object();
                            em.end_object();
                            em.end_object();
                            handled = true;
                        }
                    }
                }
            }
            if !handled {
                em.null_member(b"result");
            }
            em.end_object();
            let _ = write_frame(system, File::OUTPUT, em.as_slice());
        } else if let Some(span) = id_span {
            let mut em = Emitter::new(&mut out_buf);
            em.begin_object();
            em.string_member(b"jsonrpc", b"2.0");
            em.raw_member(b"id", span.slice(msg));
            em.key(b"error");
            em.begin_object();
            em.i64_member(b"code", -32601);
            em.string_member(b"message", b"method not found");
            em.end_object();
            em.end_object();
            let _ = write_frame(system, File::OUTPUT, em.as_slice());
        }
    }

    let mut i = 0;
    while i < MAX_DOCS {
        docs[i].close(system);
        i += 1;
    }
    exit_code
}

fn alloc_doc_slot(docs: &[OpenDoc; MAX_DOCS], uri: &[u8]) -> usize {
    if let Some(idx) = find_doc(docs, uri) {
        return idx;
    }
    let mut i = 0;
    while i < MAX_DOCS {
        if !docs[i].active {
            return i;
        }
        i += 1;
    }
    0
}

fn collect_diagnostics(
    system: &mut System,
    temp_dir: &[u8],
    doc: &mut OpenDoc,
    text: &[u8],
    out: &mut [DiagItem; MAX_DIAGS],
) -> usize {
    let mut count = 0usize;

    if let Ok(input) = Input::new(system, doc.file, None, PAGES) {
        let mut reader = LispReader::new(input, 0, Limits::new());
        if let Ok(mut nodes) = Nodes::new(system, temp_dir, PAGES) {
            loop {
                match reader.run(system, &mut nodes) {
                    Ok(true) => {}
                    Ok(false) => break,
                    Err(err) => {
                        if count < MAX_DIAGS {
                            let off = reader.position.offset;
                            let (sl, sc) = match &mut doc.line_index {
                                Some(li) => li.line_col_zero(system, off).unwrap_or((0, 0)),
                                None => (0, 0),
                            };
                            let mut d = DiagItem::empty();
                            d.start_line = sl;
                            d.start_col = sc;
                            d.end_line = sl;
                            d.end_col = sc + 1;
                            d.severity = 1;
                            d.set_code(err.code().as_bytes());
                            d.set_msg(b"CAP LISP syntax error");
                            out[count] = d;
                            count += 1;
                        }
                        break;
                    }
                }
            }
            nodes.finish(system);
        }
        reader.input.finish();
    }

    struct Marker {
        pat: &'static [u8],
        sev: u8,
        code: &'static [u8],
        msg: &'static [u8],
    }
    let markers: [Marker; 4] = [
        Marker {
            pat: b":unproven",
            sev: 2,
            code: b"W036",
            msg: b"spatial/temporal obligation marked :unproven; run cap-prove upgrade or add bounds",
        },
        Marker {
            pat: b"(axiom ",
            sev: 1,
            code: b"P003",
            msg: b"unchecked (axiom ...) rejected by cap-kernel by default",
        },
        Marker {
            pat: b"(unsafe {:ignore",
            sev: 2,
            code: b"P004",
            msg: b"suppressed safety check (unsafe {:ignore ...}) requires proof upgrade",
        },
        Marker {
            pat: b":pre [false]",
            sev: 1,
            code: b"P002",
            msg: b"contradictory :pre [false] makes contract vacuous",
        },
    ];

    let mut mi = 0;
    while mi < markers.len() {
        let pat = markers[mi].pat;
        let sev = markers[mi].sev;
        let code = markers[mi].code;
        let msg = markers[mi].msg;
        let mut from = 0usize;
        while count < MAX_DIAGS
            && let Some(idx) = find_substr(text, pat, from)
        {
            let (sl, sc) = match &mut doc.line_index {
                Some(li) => li.line_col_zero(system, idx as u64).unwrap_or((0, 0)),
                None => (0, 0),
            };
            let (el, ec) = match &mut doc.line_index {
                Some(li) => li
                    .line_col_zero(system, (idx + pat.len()) as u64)
                    .unwrap_or((sl, sc + pat.len() as u32)),
                None => (sl, sc + pat.len() as u32),
            };
            let mut d = DiagItem::empty();
            d.start_line = sl;
            d.start_col = sc;
            d.end_line = el;
            d.end_col = ec;
            d.severity = sev;
            d.set_code(code);
            d.set_msg(msg);
            out[count] = d;
            count += 1;
            from = idx + pat.len();
        }
        mi += 1;
    }

    count
}

fn find_doc(docs: &[OpenDoc; MAX_DOCS], uri: &[u8]) -> Option<usize> {
    let mut i = 0;
    while i < MAX_DOCS {
        if docs[i].active && docs[i].uri_slice() == uri {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn find_substr(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() || from + needle.len() > hay.len() {
        return None;
    }
    let mut i = from;
    while i + needle.len() <= hay.len() {
        if &hay[i..i + needle.len()] == needle {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn form_kind_label(kind: FormKind) -> &'static [u8] {
    match kind {
        FormKind::Defn => b"defn",
        FormKind::Declare => b"declare",
        FormKind::Define => b"define",
        FormKind::Def => b"def",
        FormKind::Struct => b"struct",
        FormKind::Record => b"record",
        FormKind::Extern => b"extern",
        FormKind::CombineRule => b"combine-rule",
        _ => b"form",
    }
}

fn is_sym_char(b: u8) -> bool {
    !(b == b' '
        || b == b'\t'
        || b == b'\r'
        || b == b'\n'
        || b == b'('
        || b == b')'
        || b == b'['
        || b == b']'
        || b == b'{'
        || b == b'}'
        || b == b';'
        || b == b'"'
        || b == b',')
}

fn lookup_across_docs(
    system: &mut System,
    docs: &mut [OpenDoc; MAX_DOCS],
    preferred_idx: usize,
    sym: &[u8],
) -> Option<(usize, FormEntry)> {
    if preferred_idx < MAX_DOCS
        && docs[preferred_idx].active
        && let Some(fi) = &mut docs[preferred_idx].form_index
        && let Ok(Some(e)) = fi.lookup(system, sym)
    {
        return Some((preferred_idx, e));
    }
    let mut i = 0;
    while i < MAX_DOCS {
        if i != preferred_idx
            && docs[i].active
            && let Some(fi) = &mut docs[i].form_index
            && let Ok(Some(e)) = fi.lookup(system, sym)
        {
            return Some((i, e));
        }
        i += 1;
    }
    None
}

fn publish_diagnostics(
    system: &mut System,
    out_buf: &mut [u8; MAX_FRAME],
    uri: &[u8],
    diags: &[DiagItem],
    count: usize,
) {
    let mut em = Emitter::new(out_buf);
    em.begin_object();
    em.string_member(b"jsonrpc", b"2.0");
    em.string_member(b"method", b"textDocument/publishDiagnostics");
    em.key(b"params");
    em.begin_object();
    em.string_member(b"uri", uri);
    em.key(b"diagnostics");
    em.begin_array();
    let mut i = 0;
    while i < count {
        let d = &diags[i];
        em.begin_object();
        em.key(b"range");
        em.begin_object();
        em.key(b"start");
        em.begin_object();
        em.u64_member(b"line", d.start_line as u64);
        em.u64_member(b"character", d.start_col as u64);
        em.end_object();
        em.key(b"end");
        em.begin_object();
        em.u64_member(b"line", d.end_line as u64);
        em.u64_member(b"character", d.end_col as u64);
        em.end_object();
        em.end_object();
        em.u64_member(b"severity", d.severity as u64);
        em.string_member(b"code", &d.code[..d.code_len]);
        em.string_member(b"source", b"cap-lsp");
        em.string_member(b"message", &d.msg[..d.msg_len]);
        em.end_object();
        i += 1;
    }
    em.end_array();
    em.end_object();
    em.end_object();
    let _ = write_frame(system, File::OUTPUT, em.as_slice());
}

fn word_at_offset(system: &mut System, doc: &OpenDoc, offset: u64, out: &mut [u8; 128]) -> usize {
    let mut input = match Input::new(system, doc.file, None, PAGES) {
        Ok(i) => i,
        Err(_) => return 0,
    };
    let mut start = offset;
    while start > 0 {
        match input.byte(system, start - 1) {
            Ok(Some(b)) if is_sym_char(b) => start -= 1,
            _ => break,
        }
    }
    let mut len = 0usize;
    let mut cur = start;
    while len < out.len() {
        match input.byte(system, cur) {
            Ok(Some(b)) if is_sym_char(b) => {
                out[len] = b;
                len += 1;
                cur += 1;
            }
            _ => break,
        }
    }
    input.finish();
    len
}
