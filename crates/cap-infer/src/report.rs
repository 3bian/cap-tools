// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod report_entry;
pub mod report_view;

use cap_common::facts::writer::Writer;
use cap_common::report::color::{BOLD, CYAN, Color, GREEN, RED, RESET, YELLOW};
use cap_common::report::format::Format;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::number::decimal;

use crate::finding::Finding;
pub use crate::report::report_entry::ReportEntry;
pub use crate::report::report_view::ReportView;
use crate::safety::Safety;
use crate::verdict::Verdict;

pub const MAX_ENTRIES: usize = 512;
const MAX_HOTSPOTS: usize = 16;

pub struct Report {
    entries: [ReportEntry; MAX_ENTRIES],
    count: usize,
    total_overflow: usize,
}

impl Report {
    pub fn count(&self) -> usize {
        self.count
    }

    pub fn entry(&self, index: usize) -> &ReportEntry {
        &self.entries[index]
    }

    pub fn new() -> Report {
        Report {
            entries: [ReportEntry::EMPTY; MAX_ENTRIES],
            count: 0,
            total_overflow: 0,
        }
    }

    pub fn push(&mut self, entry: ReportEntry) {
        let mut i = 0;
        while i < self.count {
            let e = &self.entries[i];
            if e.line == entry.line
                && e.file_bytes() == entry.file_bytes()
                && e.function_bytes() == entry.function_bytes()
                && e.domain_bytes() == entry.domain_bytes()
                && e.kind_bytes() == entry.kind_bytes()
                && e.subject_bytes() == entry.subject_bytes()
            {
                return;
            }
            i += 1;
        }
        if self.count < MAX_ENTRIES {
            self.entries[self.count] = entry;
            self.count += 1;
        } else {
            self.total_overflow += 1;
        }
    }

    pub fn push_finding(&mut self, file: &[u8], function: &[u8], finding: &Finding) {
        let domain: &[u8] = match finding.safety {
            Safety::Spatial => b"spatial",
            Safety::Temporal => b"temporal",
            Safety::Raii => b"raii",
        };
        let (severity, verdict): (&[u8], &[u8]) = match finding.verdict {
            Verdict::Violation => (b"error", b"violation"),
            Verdict::Unproven => (b"warning", b"unproven"),
            Verdict::Capability | Verdict::SoftCapability | Verdict::Proven => {
                (b"info", finding.verdict.name())
            }
        };
        let kind: &[u8] = match finding.wrong {
            Some(w) => w.name(),
            None => match finding.reason {
                Some(r) => r.name(),
                None => b"finding",
            },
        };
        let enforced: &[u8] = finding.enforced_by.name();
        let line = u64::from(finding.span.start.line);
        let detail = if finding.detail_length > 0 {
            finding.detail_text()
        } else {
            kind
        };
        let action = if finding.action_length > 0 {
            finding.action_text()
        } else {
            b"add explicit bounds/lifetime contract or narrow capability"
        };
        self.push(ReportEntry::new(
            file,
            line,
            function,
            domain,
            kind,
            severity,
            verdict,
            enforced,
            finding.subject.get(),
            detail,
            action,
        ));
    }

    pub fn render(
        &self,
        system: &mut System,
        sink: File,
        view: ReportView,
        format: Format,
        color: Color,
    ) {
        if !view.is_active() {
            return;
        }
        if format == Format::Lisp {
            self.render_lisp(system, sink, view);
        } else {
            self.render_human(system, sink, view, color.enabled(system, sink));
        }
    }

    pub fn write_facts(&self, system: &mut System, writer: &mut Writer, unit: u64) {
        let mut i = 0;
        while i < self.count {
            let e = &self.entries[i];
            let _ = writer.row(system, b"infer_finding");
            let _ = writer.u64(unit);
            let _ = writer.str(e.file_bytes());
            let _ = writer.u64(e.line);
            let _ = writer.str(e.function_bytes());
            let _ = writer.sym(e.domain_bytes());
            let _ = writer.sym(e.kind_bytes());
            let _ = writer.sym(e.severity_bytes());
            let _ = writer.sym(e.verdict_bytes());
            let _ = writer.sym(e.enforced_by_bytes());
            let _ = writer.str(e.subject_bytes());
            let _ = writer.str(e.detail_bytes());
            let _ = writer.str(e.action_bytes());
            let _ = writer.end(system);
            i += 1;
        }
    }

    fn counts(&self, view: ReportView) -> (usize, usize, usize, usize, usize, usize) {
        let mut total = 0usize;
        let mut spatial = 0usize;
        let mut temporal = 0usize;
        let mut raii = 0usize;
        let mut concurrency = 0usize;
        let mut purecap = 0usize;
        let mut i = 0;
        while i < self.count {
            let d = self.entries[i].domain_bytes();
            if view.includes_domain(d) {
                total += 1;
                match d {
                    b"spatial" => spatial += 1,
                    b"temporal" => temporal += 1,
                    b"raii" => raii += 1,
                    b"concurrency" => concurrency += 1,
                    b"purecap" => purecap += 1,
                    _ => {}
                }
            }
            i += 1;
        }
        (total, spatial, temporal, raii, concurrency, purecap)
    }

    fn render_hotspots(&self, system: &mut System, sink: File, view: ReportView, colored: bool) {
        let mut names = [[0u8; 64]; MAX_HOTSPOTS];
        let mut lens = [0usize; MAX_HOTSPOTS];
        let mut hits = [0usize; MAX_HOTSPOTS];
        let mut hcount = 0usize;
        let mut i = 0;
        while i < self.count {
            let e = &self.entries[i];
            if view.includes_domain(e.domain_bytes()) {
                let f = e.function_bytes();
                let mut found = false;
                let mut j = 0;
                while j < hcount {
                    if &names[j][..lens[j]] == f {
                        hits[j] += 1;
                        found = true;
                        break;
                    }
                    j += 1;
                }
                if !found && hcount < MAX_HOTSPOTS {
                    let n = if f.len() > 64 { 64 } else { f.len() };
                    names[hcount][..n].copy_from_slice(&f[..n]);
                    lens[hcount] = n;
                    hits[hcount] = 1;
                    hcount += 1;
                }
            }
            i += 1;
        }
        if hcount == 0 {
            return;
        }
        let mut a = 0;
        while a < hcount {
            let mut b = a + 1;
            while b < hcount {
                if hits[b] > hits[a] {
                    names.swap(a, b);
                    lens.swap(a, b);
                    hits.swap(a, b);
                }
                b += 1;
            }
            a += 1;
        }
        if colored {
            let _ = system.write(sink, BOLD);
        }
        let _ = system.write(sink, b"  hotspots:\n");
        if colored {
            let _ = system.write(sink, RESET);
        }
        let mut k = 0;
        while k < hcount {
            let _ = system.write(sink, b"    ");
            let mut digits = [0u8; 20];
            let dn = decimal(hits[k] as u64, &mut digits);
            let _ = system.write(sink, &digits[..dn]);
            let _ = system.write(sink, b"  ");
            let _ = system.write(sink, &names[k][..lens[k]]);
            let _ = system.write(sink, b"\n");
            k += 1;
        }
    }

    fn render_human(&self, system: &mut System, sink: File, view: ReportView, colored: bool) {
        let (total, spatial, temporal, raii, concurrency, purecap) = self.counts(view);
        if colored {
            let _ = system.write(sink, BOLD);
            let _ = system.write(sink, CYAN);
        }
        let _ = system.write(sink, b"cap-infer report [view=");
        let _ = system.write(sink, view.name());
        let _ = system.write(sink, b"]");
        if colored {
            let _ = system.write(sink, RESET);
        }
        let _ = system.write(sink, b"\n");

        write_kv_u64(system, sink, b"  total:       ", total as u64);
        write_kv_u64(system, sink, b"  spatial:     ", spatial as u64);
        write_kv_u64(system, sink, b"  temporal:    ", temporal as u64);
        write_kv_u64(system, sink, b"  raii:        ", raii as u64);
        write_kv_u64(system, sink, b"  concurrency: ", concurrency as u64);
        write_kv_u64(system, sink, b"  purecap:     ", purecap as u64);

        if view == ReportView::Hotspots || view == ReportView::All {
            self.render_hotspots(system, sink, view, colored);
        }

        if view == ReportView::Purecap || view == ReportView::All {
            let mut i = 0;
            while i < self.count {
                let e = &self.entries[i];
                if view.includes_domain(e.domain_bytes()) {
                    write_finding_line(system, sink, e, colored);
                }
                i += 1;
            }
        }
        if self.total_overflow > 0 {
            write_kv_u64(system, sink, b"  truncated:   ", self.total_overflow as u64);
        }
    }

    fn render_lisp(&self, system: &mut System, sink: File, view: ReportView) {
        let (total, spatial, temporal, raii, concurrency, purecap) = self.counts(view);
        let _ = system.write(sink, b"(report {:view :");
        let _ = system.write(sink, view.name());
        let _ = system.write(sink, b", :summary {:total ");
        write_u64(system, sink, total as u64);
        let _ = system.write(sink, b", :spatial ");
        write_u64(system, sink, spatial as u64);
        let _ = system.write(sink, b", :temporal ");
        write_u64(system, sink, temporal as u64);
        let _ = system.write(sink, b", :raii ");
        write_u64(system, sink, raii as u64);
        let _ = system.write(sink, b", :concurrency ");
        write_u64(system, sink, concurrency as u64);
        let _ = system.write(sink, b", :purecap ");
        write_u64(system, sink, purecap as u64);
        let _ = system.write(sink, b"}, :findings [");
        let mut first = true;
        let mut i = 0;
        while i < self.count {
            let e = &self.entries[i];
            if view.includes_domain(e.domain_bytes()) {
                if !first {
                    let _ = system.write(sink, b" ");
                }
                first = false;
                let _ = system.write(sink, b"{:file ");
                write_quoted(system, sink, e.file_bytes());
                let _ = system.write(sink, b", :line ");
                write_u64(system, sink, e.line);
                let _ = system.write(sink, b", :function ");
                write_quoted(system, sink, e.function_bytes());
                let _ = system.write(sink, b", :domain :");
                let _ = system.write(sink, e.domain_bytes());
                let _ = system.write(sink, b", :kind :");
                let _ = system.write(sink, e.kind_bytes());
                let _ = system.write(sink, b", :severity :");
                let _ = system.write(sink, e.severity_bytes());
                let _ = system.write(sink, b", :verdict :");
                let _ = system.write(sink, e.verdict_bytes());
                let _ = system.write(sink, b", :enforced_by :");
                let _ = system.write(sink, e.enforced_by_bytes());
                let _ = system.write(sink, b", :subject ");
                write_quoted(system, sink, e.subject_bytes());
                let _ = system.write(sink, b", :detail ");
                write_quoted(system, sink, e.detail_bytes());
                let _ = system.write(sink, b", :action ");
                write_quoted(system, sink, e.action_bytes());
                let _ = system.write(sink, b"}");
            }
            i += 1;
        }
        let _ = system.write(sink, b"]})\n");
    }
}

fn write_finding_line(system: &mut System, sink: File, e: &ReportEntry, colored: bool) {
    let _ = system.write(sink, b"  ");
    if colored {
        let color_code = match e.severity_bytes() {
            b"error" => RED,
            b"warning" => YELLOW,
            _ => GREEN,
        };
        let _ = system.write(sink, color_code);
    }
    let _ = system.write(sink, e.severity_bytes());
    if colored {
        let _ = system.write(sink, RESET);
    }
    let _ = system.write(sink, b"[");
    let _ = system.write(sink, e.domain_bytes());
    let _ = system.write(sink, b"/");
    let _ = system.write(sink, e.kind_bytes());
    let _ = system.write(sink, b"] ");
    let _ = system.write(sink, e.file_bytes());
    let _ = system.write(sink, b":");
    write_u64(system, sink, e.line);
    let _ = system.write(sink, b" ");
    let _ = system.write(sink, e.function_bytes());
    let _ = system.write(sink, b": ");
    let _ = system.write(sink, e.detail_bytes());
    if !e.action_bytes().is_empty() {
        let _ = system.write(sink, b" -> ");
        let _ = system.write(sink, e.action_bytes());
    }
    let _ = system.write(sink, b"\n");
}

fn write_kv_u64(system: &mut System, sink: File, label: &[u8], value: u64) {
    let _ = system.write(sink, label);
    write_u64(system, sink, value);
    let _ = system.write(sink, b"\n");
}

fn write_quoted(system: &mut System, sink: File, text: &[u8]) {
    let _ = system.write(sink, b"\"");
    let mut i = 0;
    while i < text.len() {
        let b = text[i];
        if b == b'"' || b == b'\\' {
            let _ = system.write(sink, b"\\");
        }
        let _ = system.write(sink, &[b]);
        i += 1;
    }
    let _ = system.write(sink, b"\"");
}

fn write_u64(system: &mut System, sink: File, value: u64) {
    let mut digits = [0u8; 20];
    let n = decimal(value, &mut digits);
    let _ = system.write(sink, &digits[..n]);
}
