// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ReportView {
    All,
    Hotspots,
    None,
    Purecap,
    Summary,
}

impl ReportView {
    pub fn includes_domain(self, domain: &[u8]) -> bool {
        match self {
            ReportView::None => false,
            ReportView::Purecap => domain == b"purecap",
            ReportView::All | ReportView::Hotspots | ReportView::Summary => true,
        }
    }

    pub fn is_active(self) -> bool {
        self != ReportView::None
    }

    pub fn name(self) -> &'static [u8] {
        match self {
            ReportView::All => b"all",
            ReportView::Hotspots => b"hotspots",
            ReportView::None => b"none",
            ReportView::Purecap => b"purecap",
            ReportView::Summary => b"summary",
        }
    }

    pub fn parse(text: &[u8]) -> Option<ReportView> {
        match text {
            b"all" => Some(ReportView::All),
            b"hotspots" => Some(ReportView::Hotspots),
            b"purecap" => Some(ReportView::Purecap),
            b"summary" => Some(ReportView::Summary),
            _ => None,
        }
    }
}
