// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! LISP-direct safety retrofitting passes (`RETRO-004`, `RETRO-005`, `RETRO-007`,
//! `INF-007`, `RUSTC-005`):
//! - Cross-TU spatial lattice (`Unchecked < Single < Buffer`) and non-unification
//!   wildness localization with unlocking-impact ranking.
//! - Polonius-inspired `Loan`/`OriginSet` permissive (`Must`) vs strict (`May`)
//!   lifetime analysis (including container invalidation & destructor-use checks).
//! - Versioned `-fspatial-safety=N` / `-Wunsafe-buffer-usage` diagnostic profile
//!   filtering with `argv`-in-`main` and non-dereferenced one-past-the-end exclusions.
//! - Lifetime-checked Rust FFI signature emission from lowered C/C++ safety metadata.

pub mod allocation_site;
pub mod assurance_mode;
pub mod cross_tu_summary;
pub mod edge_case_decision;
pub mod escape_state;
pub mod ffi_param_meta;
pub mod lifetime_mode;
pub mod loan;
pub mod loan_issue;
pub mod nll_issue;
pub mod nll_issue_kind;
pub mod nll_lease_pass;
pub mod origin_set;
pub mod ownership_target;
pub mod pinning_violation;
pub mod pointer_kind;
pub mod quarantine_kind;
pub mod reentrancy_site;
pub mod repair_candidate;
pub mod repair_oracle_kind;
pub mod repair_reject_reason;
pub mod retrofit_profile;
pub mod retrofit_profile_error;
pub mod retrofit_strategy;
pub mod spatial_class;
pub mod spatial_profile;
pub mod summary_node;
pub mod summary_node_kind;
pub mod wildness_graph;
pub mod wildness_pass;

use cap_common::lisp::kind::Kind as NodeKind;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;

use crate::error::Error;
pub use crate::retrofit::allocation_site::AllocationSite;
pub use crate::retrofit::assurance_mode::AssuranceMode;
pub use crate::retrofit::cross_tu_summary::CrossTuSummary;
pub use crate::retrofit::edge_case_decision::EdgeCaseDecision;
pub use crate::retrofit::escape_state::EscapeState;
pub use crate::retrofit::ffi_param_meta::FfiParamMeta;
pub use crate::retrofit::lifetime_mode::LifetimeMode;
pub use crate::retrofit::loan::Loan;
pub use crate::retrofit::loan_issue::LoanIssue;
pub use crate::retrofit::nll_issue::NllIssue;
pub use crate::retrofit::nll_issue_kind::NllIssueKind;
pub use crate::retrofit::nll_lease_pass::NllLeasePass;
pub use crate::retrofit::origin_set::OriginSet;
pub use crate::retrofit::ownership_target::OwnershipTarget;
pub use crate::retrofit::pinning_violation::PinningViolation;
pub use crate::retrofit::pointer_kind::PointerKind;
pub use crate::retrofit::quarantine_kind::QuarantineKind;
pub use crate::retrofit::reentrancy_site::ReentrancySite;
pub use crate::retrofit::repair_candidate::RepairCandidate;
pub use crate::retrofit::repair_oracle_kind::RepairOracleKind;
pub use crate::retrofit::repair_reject_reason::RepairRejectReason;
pub use crate::retrofit::retrofit_profile::RetrofitProfile;
pub use crate::retrofit::retrofit_profile_error::RetrofitProfileError;
pub use crate::retrofit::retrofit_strategy::RetrofitStrategy;
pub use crate::retrofit::spatial_class::SpatialClass;
pub use crate::retrofit::spatial_profile::SpatialProfile;
pub use crate::retrofit::summary_node::SummaryNode;
pub use crate::retrofit::summary_node_kind::SummaryNodeKind;
pub use crate::retrofit::wildness_graph::WildnessGraph;
pub use crate::retrofit::wildness_pass::WildnessPass;
use crate::source::child;
use crate::source::get;
use crate::source::head;
use crate::source::headed;
use crate::source::is_map;
use crate::source::is_vector;
use crate::source::next;

pub const MAX_LOANS: usize = 64;
pub const MAX_VARS: usize = 64;

#[derive(Clone, Copy)]
struct NllVar {
    name: crate::text::Name,
    is_local: bool,
    is_view: bool,
    /// Bitmask of variable indices in `NllLeasePass::vars` that this view originates from.
    origins: u64,
    last_use_step: u32,
}

/// Audit a CAP LISP record/call/local/closure site for WebKit Safer C++ structural re-entrancy
/// pinning rules and borrowed-view lease/CHERI pairing (`RETRO-017`, `RETRO-008`).
pub fn check_reentrancy_pinning(site: &ReentrancySite) -> Result<(), PinningViolation> {
    if site.has_uncounted_record_member {
        return Err(PinningViolation::UncountedMember);
    }
    if site.closure_captures_uncounted_ptr {
        return Err(PinningViolation::UncountedLambdaCapture);
    }
    if !site.locally_pinned_with_protect {
        if site.passes_unpinned_raw_arg_across_reentrant_call {
            return Err(PinningViolation::UncountedCallArg);
        }
        if site.holds_unpinned_local_across_reentrant_call {
            return Err(PinningViolation::UncountedLocalVar);
        }
    }
    if site.uses_borrowed_slice_view
        && !site.protected_by_cap_lease
        && !site.protected_by_cheri_hardware
    {
        return Err(PinningViolation::UnprotectedBorrowedView);
    }
    Ok(())
}

/// Classify a heap allocation into `(own T)` / `unique_ptr`, borrowed/weak lease,
/// `shared_ptr`, or quarantined `unsafe`, enforcing the ~80% single-owner discipline
/// and preserving template-aliased `gsl::owner<T>` metadata (`RETRO-016`, `INF-008`).
pub fn classify_escape_ownership(site: &AllocationSite) -> OwnershipTarget {
    if site.is_unverifiable_void_ptr {
        return OwnershipTarget::RawQuarantined;
    }
    if site.is_gsl_owner_template_alias {
        return if site.shared_across_owners {
            if site.cyclic_back_edge {
                OwnershipTarget::BorrowedLease
            } else {
                OwnershipTarget::SharedRc
            }
        } else {
            OwnershipTarget::OwnUnique
        };
    }
    if site.shared_across_owners {
        if site.cyclic_back_edge {
            OwnershipTarget::BorrowedLease
        } else {
            OwnershipTarget::SharedRc
        }
    } else {
        OwnershipTarget::OwnUnique
    }
}

/// Inspect a C/C++ line for quarantine markers so file-wide `#pragma allow_unsafe_buffers`
/// can be decomposed into site-level `(unsafe {:safety "..."} ...)` markers while
/// hot/SIMD files can opt out via `__ptrcheck_abi_assume_unsafe_indexable()`.
pub fn classify_quarantine(line: &[u8]) -> QuarantineKind {
    if contains_subslice(line, b"__ptrcheck_abi_assume_unsafe_indexable") {
        QuarantineKind::AbiAssumeUnsafeIndexable
    } else if contains_subslice(line, b"allow_unsafe_buffers") {
        QuarantineKind::FileWideAllowUnsafeBuffers
    } else if contains_subslice(line, b"UNSAFE_TODO") || contains_subslice(line, b"unsafe {:safety")
    {
        QuarantineKind::SiteLevelUnsafeTodo
    } else {
        QuarantineKind::None
    }
}

fn contains_subslice(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || needle.len() > haystack.len() {
        return false;
    }
    let mut i = 0;
    while i + needle.len() <= haystack.len() {
        if &haystack[i..i + needle.len()] == needle {
            return true;
        }
        i += 1;
    }
    false
}

/// Write a lifetime-checked Rust FFI signature (e.g. `pub fn view<'a>(p: &'a [u8]) -> &'a u8`)
/// into `out`, returning the number of bytes written.
pub fn emit_rust_ffi_signature(
    fn_name: &[u8],
    params: &[FfiParamMeta<'_>],
    ret_elem_ty: Option<&[u8]>,
    ret_is_mut: bool,
    out: &mut [u8],
) -> usize {
    let mut pos = 0usize;
    let mut needs_lt = false;
    let mut i = 0;
    while i < params.len() {
        if params[i].lifetimebound {
            needs_lt = true;
            break;
        }
        i += 1;
    }
    push_bytes(out, &mut pos, b"pub fn ");
    push_bytes(out, &mut pos, fn_name);
    if needs_lt {
        push_bytes(out, &mut pos, b"<'a>");
    }
    push_bytes(out, &mut pos, b"(");
    i = 0;
    while i < params.len() {
        if i > 0 {
            push_bytes(out, &mut pos, b", ");
        }
        let p = &params[i];
        push_bytes(out, &mut pos, p.name);
        push_bytes(out, &mut pos, b": ");
        if p.lifetimebound {
            push_bytes(out, &mut pos, if p.is_mut { b"&'a mut " } else { b"&'a " });
        } else if p.noescape || p.has_count {
            push_bytes(out, &mut pos, if p.is_mut { b"&mut " } else { b"&" });
        } else {
            push_bytes(out, &mut pos, if p.is_mut { b"*mut " } else { b"*const " });
        }
        if p.has_count {
            push_bytes(out, &mut pos, b"[");
            push_bytes(out, &mut pos, p.elem_ty);
            push_bytes(out, &mut pos, b"]");
        } else {
            push_bytes(out, &mut pos, p.elem_ty);
        }
        i += 1;
    }
    push_bytes(out, &mut pos, b")");
    if let Some(rt) = ret_elem_ty {
        push_bytes(out, &mut pos, b" -> ");
        if needs_lt {
            push_bytes(
                out,
                &mut pos,
                if ret_is_mut { b"&'a mut " } else { b"&'a " },
            );
        }
        push_bytes(out, &mut pos, rt);
    }
    pos
}

pub fn evaluate_array_index_edge(
    index_is_signed: bool,
    const_index: Option<i64>,
    array_len: u64,
    is_address_only: bool,
) -> EdgeCaseDecision {
    if let Some(k) = const_index {
        if k < 0 {
            return EdgeCaseDecision::RejectOutOfBounds;
        }
        let uk = k as u64;
        if uk == array_len {
            return if is_address_only {
                EdgeCaseDecision::LowerToEmptyTailSubspan
            } else {
                EdgeCaseDecision::RejectOutOfBounds
            };
        }
        if uk > array_len {
            return EdgeCaseDecision::RejectOutOfBounds;
        }
        return if index_is_signed {
            EdgeCaseDecision::CastSignedIndexChecked
        } else {
            EdgeCaseDecision::InBoundsElement
        };
    }
    if index_is_signed {
        EdgeCaseDecision::CastSignedIndexChecked
    } else {
        EdgeCaseDecision::InBoundsElement
    }
}

pub fn evaluate_callback_abi_edge(
    is_external_callback: bool,
    expects_single_abi: bool,
    arg_is_unsafe_indexable: bool,
) -> Option<EdgeCaseDecision> {
    if is_external_callback && expects_single_abi && arg_is_unsafe_indexable {
        Some(EdgeCaseDecision::PreserveSingleCallbackAbi)
    } else {
        None
    }
}

pub fn evaluate_pointer_forging_edge(cross_allocation_delta: bool) -> Option<EdgeCaseDecision> {
    if cross_allocation_delta {
        Some(EdgeCaseDecision::RefactorToExplicitSizeField)
    } else {
        None
    }
}

/// Returns `true` if a canonical CAP LISP `(record ...)` form contains an uncounted raw `(ptr ...)` field.
pub fn lisp_record_has_uncounted_member(
    system: &mut System,
    nodes: &mut Nodes,
    root: u32,
) -> Result<bool, Error> {
    if !headed(system, nodes, root, b"record")? {
        return Ok(false);
    }
    let name_node = child(system, nodes, root, 1)?;
    if name_node == NO_NODE {
        return Ok(false);
    }
    let mut fields = next(system, nodes, name_node)?;
    if is_map(system, nodes, fields)? {
        fields = next(system, nodes, fields)?;
    }
    if !is_vector(system, nodes, fields)? {
        return Ok(false);
    }
    let mut at = get(system, nodes, fields)?.first;
    while at != NO_NODE {
        let ty = next(system, nodes, at)?;
        if ty == NO_NODE {
            break;
        }
        let mut after_ty = next(system, nodes, ty)?;
        let mut counted = false;
        if is_map(system, nodes, after_ty)? {
            let c = crate::source::lookup(system, nodes, after_ty, b":counted")?;
            if c != NO_NODE
                && let Some(sym) = crate::source::symbol(system, nodes, c)?
                && sym.is(b"true")
            {
                counted = true;
            }
            after_ty = next(system, nodes, after_ty)?;
        }
        if !counted && headed(system, nodes, ty, b"ptr")? {
            return Ok(true);
        }
        let _ = head(system, nodes, ty)?;
        at = after_ty;
    }
    Ok(false)
}

fn push_bytes(out: &mut [u8], pos: &mut usize, bytes: &[u8]) {
    let mut i = 0;
    while i < bytes.len() && *pos < out.len() {
        out[*pos] = bytes[i];
        *pos += 1;
        i += 1;
    }
}

fn push_u32(out: &mut [u8], pos: &mut usize, mut v: u32) {
    if v == 0 {
        push_bytes(out, pos, b"0");
        return;
    }
    let mut digits = [0u8; 10];
    let mut len = 0usize;
    while v > 0 {
        digits[len] = b'0' + (v % 10) as u8;
        v /= 10;
        len += 1;
    }
    while len > 0 {
        len -= 1;
        push_bytes(out, pos, &digits[len..len + 1]);
    }
}

/// Inspect a canonical CAP LISP `(record Name [field1 ty1 ...])` node directly (`RETRO-017`),
/// returning `Err(PinningViolation::UncountedMember)` if any field has a raw `(ptr ...)` type
/// without `{:counted true}` / `(own ...)` ownership wrapping.
pub fn scan_lisp_record_reentrancy(
    system: &mut System,
    nodes: &mut Nodes,
    root: u32,
) -> Result<(), Error> {
    if !headed(system, nodes, root, b"record")? {
        return Ok(());
    }
    let name_node = child(system, nodes, root, 1)?;
    if name_node == NO_NODE {
        return Ok(());
    }
    let mut fields = next(system, nodes, name_node)?;
    if is_map(system, nodes, fields)? {
        fields = next(system, nodes, fields)?;
    }
    if !is_vector(system, nodes, fields)? {
        return Ok(());
    }
    let mut at = get(system, nodes, fields)?.first;
    while at != NO_NODE {
        let ty = next(system, nodes, at)?;
        if ty == NO_NODE {
            break;
        }
        let mut after_ty = next(system, nodes, ty)?;
        let mut counted = false;
        if is_map(system, nodes, after_ty)? {
            let c = crate::source::lookup(system, nodes, after_ty, b":counted")?;
            if c != NO_NODE
                && let Some(sym) = crate::source::symbol(system, nodes, c)?
                && sym.is(b"true")
            {
                counted = true;
            }
            after_ty = next(system, nodes, after_ty)?;
        }
        if !counted && headed(system, nodes, ty, b"ptr")? {
            return Err(Error::Lisp(cap_common::lisp::error::Error::Window(
                cap_common::window::error::Error::System(1),
            )));
        }
        let _ = get(system, nodes, at)?.kind == NodeKind::Symbol;
        at = after_ty;
    }
    Ok(())
}

/// Compiler & `cap-kernel` (`:axioms 0`) acceptance gate for static-analysis-guided
/// deallocation repair (`MemFix`/`SAVER`/`EffFix`) and neuro-symbolic lifting (`RETRO-018`).
pub fn verify_repair_or_lift_gate(cand: &RepairCandidate) -> Result<(), RepairRejectReason> {
    if cand.oracle == RepairOracleKind::DynamicTestsOnly {
        return Err(RepairRejectReason::DynamicTestsOnlyForbidden);
    }
    if cand.oracle == RepairOracleKind::UnderApproxIsl && cand.claims_sound_absence_of_bugs {
        return Err(RepairRejectReason::UnderApproxClaimedSound);
    }
    if !cand.cap_lisp_check_ok {
        return Err(RepairRejectReason::FailedLispCheck);
    }
    if !cand.cap_infer_clean {
        return Err(RepairRejectReason::FailedInferCheck);
    }
    if !cand.cap_kernel_verified {
        return Err(RepairRejectReason::MissingKernelProof);
    }
    if cand.kernel_axioms != 0 {
        return Err(RepairRejectReason::NonZeroAxioms);
    }
    if cand.introduces_double_free {
        return Err(RepairRejectReason::IntroducesDoubleFree);
    }
    if cand.introduces_uaf {
        return Err(RepairRejectReason::IntroducesUaf);
    }
    if cand.unwinds_panic_across_ffi {
        return Err(RepairRejectReason::CrossFfiPanicUnwind);
    }
    Ok(())
}
