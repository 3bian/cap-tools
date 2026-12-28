// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! Pure Base Rust CAP LISP Language Server backed by paged `LineIndex` (`COM-006`)
//! and `FormIndex` (`COM-007`) with bounded memory residency (`LSP-001`-`LSP-003`).

use cap_common::lisp::form_index::{FormEntry, FormIndex, FormKind};
use cap_common::lisp::limits::Limits;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::reader::Reader;
use cap_common::options::common::VERSION;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::window::input::Input;
use cap_common::window::line_index::LineIndex;

use crate::json::{
    FrameStatus, JsonBuf, MAX_FRAME, decode_string, decode_u64, find_field, first_array_elem,
    read_frame, write_frame,
};
use crate::options::Options;

const MAX_DOCS: usize = 8;
const MAX_URI: usize = 512;
const MAX_DIAGS: usize = 32;
const PAGES: u32 = 4;

struct OpenDoc {
    active: bool,
    uri: [u8; MAX_URI],
    uri_len: usize,
    file: File,
    line_index: Option<LineIndex>,
    form_index: Option<FormIndex>,
    byte_len: usize,
}

impl OpenDoc {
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

    fn uri_slice(&self) -> &[u8] {
        &self.uri[..self.uri_len]
    }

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
}

#[derive(Clone, Copy)]
struct DiagItem {
    start_line: u32,
    start_col: u32,
    end_line: u32,
    end_col: u32,
    severity: u8, // 1=Error, 2=Warning
    code: [u8; 8],
    code_len: usize,
    msg: [u8; 160],
    msg_len: usize,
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

fn collect_diagnostics(
    system: &mut System,
    temp_dir: &[u8],
    doc: &mut OpenDoc,
    text: &[u8],
    out: &mut [DiagItem; MAX_DIAGS],
) -> usize {
    let mut count = 0usize;

    // 1. Parse all forms via canonical `cap_common::lisp::Reader` to catch exact syntax errors.
    if let Ok(input) = Input::new(system, doc.file, None, PAGES) {
        let mut reader = Reader::new(input, 0, Limits::new());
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

    // 2. Scan for live inference/proof/policy diagnostic sites (`:unproven`, `(axiom ...)`,
    //    `(unsafe {:ignore ...})`, `(:pre [false])`).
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

fn publish_diagnostics(system: &mut System, uri: &[u8], diags: &[DiagItem], count: usize) {
    let mut jb = JsonBuf::new();
    jb.put(b"{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/publishDiagnostics\",\"params\":{\"uri\":");
    jb.put_escaped(uri);
    jb.put(b",\"diagnostics\":[");
    let mut i = 0;
    while i < count {
        if i > 0 {
            jb.put(b",");
        }
        let d = &diags[i];
        jb.put(b"{\"range\":{\"start\":{\"line\":");
        jb.put_u64(d.start_line as u64);
        jb.put(b",\"character\":");
        jb.put_u64(d.start_col as u64);
        jb.put(b"},\"end\":{\"line\":");
        jb.put_u64(d.end_line as u64);
        jb.put(b",\"character\":");
        jb.put_u64(d.end_col as u64);
        jb.put(b"}},\"severity\":");
        jb.put_u64(d.severity as u64);
        jb.put(b",\"code\":");
        jb.put_escaped(&d.code[..d.code_len]);
        jb.put(b",\"source\":\"cap-lsp\",\"message\":");
        jb.put_escaped(&d.msg[..d.msg_len]);
        jb.put(b"}");
        i += 1;
    }
    jb.put(b"]}}");
    write_frame(system, jb.slice());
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

/// Extract the symbol under byte `offset` from an open document's paged file.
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

/// Run the stdio JSON-RPC Language Server event loop (`LSP-001`-`LSP-003`).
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
    let mut text_buf = [0u8; MAX_FRAME];
    let mut uri_buf = [0u8; MAX_URI];
    let mut method_buf = [0u8; 128];
    let mut diags = [DiagItem::empty(); MAX_DIAGS];
    let mut shutdown_seen = false;
    let mut exit_code = 0i32;

    loop {
        let flen = match read_frame(system, &mut frame_buf) {
            FrameStatus::Ok(n) => n,
            FrameStatus::Eof => break,
            FrameStatus::Malformed => {
                exit_code = 1;
                break;
            }
        };
        let msg = &frame_buf[..flen];
        let id_span = find_field(msg, b"id");
        let method_len = match find_field(msg, b"method") {
            Some((ms, me)) => decode_string(&msg[ms..me], &mut method_buf).unwrap_or(0),
            None => 0,
        };
        let method = &method_buf[..method_len];

        if method == b"initialize" {
            let mut jb = JsonBuf::new();
            jb.put(b"{\"jsonrpc\":\"2.0\",\"id\":");
            if let Some((is, ie)) = id_span {
                jb.put(&msg[is..ie]);
            } else {
                jb.put(b"null");
            }
            jb.put(b",\"result\":{\"capabilities\":{\"textDocumentSync\":1,\"hoverProvider\":true,\"definitionProvider\":true},\"serverInfo\":{\"name\":\"cap-lsp\",\"version\":");
            jb.put_escaped(VERSION);
            jb.put(b"}}}");
            write_frame(system, jb.slice());
        } else if method == b"initialized" {
            // Notification; no response.
        } else if method == b"shutdown" {
            shutdown_seen = true;
            let mut jb = JsonBuf::new();
            jb.put(b"{\"jsonrpc\":\"2.0\",\"id\":");
            if let Some((is, ie)) = id_span {
                jb.put(&msg[is..ie]);
            } else {
                jb.put(b"null");
            }
            jb.put(b",\"result\":null}");
            write_frame(system, jb.slice());
        } else if method == b"exit" {
            exit_code = if shutdown_seen { 0 } else { 1 };
            break;
        } else if method == b"textDocument/didOpen" {
            if let Some((ps, pe)) = find_field(msg, b"params")
                && let Some((tds, tde)) = find_field(&msg[ps..pe], b"textDocument")
            {
                let td_obj = &msg[ps + tds..ps + tde];
                if let Some((us, ue)) = find_field(td_obj, b"uri")
                    && let Some((txs, txe)) = find_field(td_obj, b"text")
                    && let Some(ulen) = decode_string(&td_obj[us..ue], &mut uri_buf)
                    && let Some(tlen) = decode_string(&td_obj[txs..txe], &mut text_buf)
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
                        publish_diagnostics(system, &uri_buf[..ulen], &diags, dcount);
                    }
                }
            }
        } else if method == b"textDocument/didChange" {
            if let Some((ps, pe)) = find_field(msg, b"params") {
                let params = &msg[ps..pe];
                if let Some((tds, tde)) = find_field(params, b"textDocument")
                    && let Some((cs, ce)) = find_field(params, b"contentChanges")
                    && let Some((us, ue)) = find_field(&params[tds..tde], b"uri")
                    && let Some(ulen) = decode_string(&params[tds + us..tds + ue], &mut uri_buf)
                    && let Some((es, ee)) = first_array_elem(&params[cs..ce])
                    && let Some((txs, txe)) = find_field(&params[cs + es..cs + ee], b"text")
                    && let Some(tlen) =
                        decode_string(&params[cs + es + txs..cs + es + txe], &mut text_buf)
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
                        publish_diagnostics(system, &uri_buf[..ulen], &diags, dcount);
                    }
                }
            }
        } else if method == b"textDocument/didClose" {
            if let Some((ps, pe)) = find_field(msg, b"params")
                && let Some((tds, tde)) = find_field(&msg[ps..pe], b"textDocument")
                && let Some((us, ue)) = find_field(&msg[ps + tds..ps + tde], b"uri")
                && let Some(ulen) = decode_string(&msg[ps + tds + us..ps + tds + ue], &mut uri_buf)
            {
                if let Some(slot) = find_doc(&docs, &uri_buf[..ulen]) {
                    docs[slot].close(system);
                }
                publish_diagnostics(system, &uri_buf[..ulen], &diags, 0);
            }
        } else if method == b"textDocument/hover" || method == b"textDocument/definition" {
            let is_hover = method == b"textDocument/hover";
            let mut jb = JsonBuf::new();
            jb.put(b"{\"jsonrpc\":\"2.0\",\"id\":");
            if let Some((is, ie)) = id_span {
                jb.put(&msg[is..ie]);
            } else {
                jb.put(b"null");
            }

            let mut handled = false;
            if let Some((ps, pe)) = find_field(msg, b"params") {
                let params = &msg[ps..pe];
                if let Some((tds, tde)) = find_field(params, b"textDocument")
                    && let Some((pos_s, pos_e)) = find_field(params, b"position")
                    && let Some((us, ue)) = find_field(&params[tds..tde], b"uri")
                    && let Some(ulen) = decode_string(&params[tds + us..tds + ue], &mut uri_buf)
                    && let Some((ls, le)) = find_field(&params[pos_s..pos_e], b"line")
                    && let Some((cs, ce)) = find_field(&params[pos_s..pos_e], b"character")
                    && let Some(line) = decode_u64(&params[pos_s + ls..pos_s + le])
                    && let Some(col) = decode_u64(&params[pos_s + cs..pos_s + ce])
                    && let Some(slot) = find_doc(&docs, &uri_buf[..ulen])
                {
                    let off_opt = match &mut docs[slot].line_index {
                        Some(li) => li.offset_of_zero(system, line as u32, col as u32).ok().flatten(),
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
                                // Seek directly to the definition form in O(1) pages via FormIndex!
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

                                jb.put(b",\"result\":{\"contents\":{\"kind\":\"markdown\",\"value\":");
                                jb.put_escaped(&md[..mp]);
                                jb.put(b"}}}");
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
                                jb.put(b",\"result\":{\"uri\":");
                                jb.put_escaped(docs[target_slot].uri_slice());
                                jb.put(b",\"range\":{\"start\":{\"line\":");
                                jb.put_u64(sl as u64);
                                jb.put(b",\"character\":");
                                jb.put_u64(sc as u64);
                                jb.put(b"},\"end\":{\"line\":");
                                jb.put_u64(el as u64);
                                jb.put(b",\"character\":");
                                jb.put_u64(ec as u64);
                                jb.put(b"}}}}");
                                handled = true;
                            }
                        }
                    }
                }
            }
            if !handled {
                jb.put(b",\"result\":null}");
            }
            write_frame(system, jb.slice());
        } else if let Some((is, ie)) = id_span {
            // Unknown request with an `id`: reply cleanly with JSON-RPC MethodNotFound (-32601).
            let mut jb = JsonBuf::new();
            jb.put(b"{\"jsonrpc\":\"2.0\",\"id\":");
            jb.put(&msg[is..ie]);
            jb.put(b",\"error\":{\"code\":-32601,\"message\":\"method not found\"}}");
            write_frame(system, jb.slice());
        }
    }

    let mut i = 0;
    while i < MAX_DOCS {
        docs[i].close(system);
        i += 1;
    }
    exit_code
}
