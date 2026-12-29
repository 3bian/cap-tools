// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod audit_violation;
pub mod binary_vendor_compartment;
pub mod board_device;
pub mod cap_opt_rewrite;
pub mod cheriot_compartment_budget;
pub mod cheriot_libcall_audit;
pub mod dynamic_cap_trace;
pub mod mmio_grant;
pub mod network_stack_policy;
pub mod retrofit_policy_profile;
pub mod rtos_global_state;
pub mod sealed_layout;
pub mod sealed_socket_cap;
pub mod stack_bounds_site;
pub mod synthesized_perms;
pub mod target_tier;

pub use crate::cheriot_audit::audit_violation::AuditViolation;
pub use crate::cheriot_audit::binary_vendor_compartment::BinaryVendorCompartment;
pub use crate::cheriot_audit::board_device::BoardDevice;
pub use crate::cheriot_audit::cap_opt_rewrite::CapOptRewrite;
pub use crate::cheriot_audit::cheriot_compartment_budget::CheriotCompartmentBudget;
pub use crate::cheriot_audit::cheriot_libcall_audit::CheriotLibcallAudit;
pub use crate::cheriot_audit::dynamic_cap_trace::DynamicCapTrace;
pub use crate::cheriot_audit::mmio_grant::MmioGrant;
pub use crate::cheriot_audit::network_stack_policy::NetworkStackPolicy;
pub use crate::cheriot_audit::retrofit_policy_profile::RetrofitPolicyProfile;
pub use crate::cheriot_audit::rtos_global_state::RtosGlobalState;
pub use crate::cheriot_audit::sealed_layout::SealedLayout;
pub use crate::cheriot_audit::sealed_socket_cap::SealedSocketCap;
pub use crate::cheriot_audit::stack_bounds_site::StackBoundsSite;
pub use crate::cheriot_audit::synthesized_perms::SynthesizedPerms;
pub use crate::cheriot_audit::target_tier::TargetTier;

pub const CHERIOT_CGP_BUDGET_BYTES: u64 = 4096;
pub const CHERIOT_EXPORT_MAX_DISP_BYTES: u64 = 65536;
pub const MAX_ENTRIES: usize = 64;

pub fn audit_binary_vendor_compartment_sbom(
    vendor: &BinaryVendorCompartment<'_>,
) -> Result<(), AuditViolation> {
    if vendor.pre_link_elf_section.is_empty() || vendor.post_link_elf_section.is_empty() {
        return Err(AuditViolation::EmptyRelationFailClosed);
    }
    let pre_hash = sha256(vendor.pre_link_elf_section);
    let post_hash = sha256(vendor.post_link_elf_section);
    if pre_hash != vendor.expected_sbom_sha256 || post_hash != vendor.expected_sbom_sha256 {
        return Err(AuditViolation::BinaryVendorSbomViolation);
    }
    if !vendor.mmio_grants.is_empty() {
        return Err(AuditViolation::UnauthorizedMmioOwner);
    }
    let mut i = 0;
    while i < vendor.actual_exports.len() {
        let sym = vendor.actual_exports[i];
        let mut ok = false;
        let mut a = 0;
        while a < vendor.allowed_exports.len() {
            if structural_export_matches(sym, vendor.allowed_exports[a]) {
                ok = true;
                break;
            }
            a += 1;
        }
        if !ok {
            return Err(AuditViolation::DisallowedExportSymbol);
        }
        i += 1;
    }
    Ok(())
}

pub fn audit_build_flag_policy(
    tier: TargetTier,
    flags: &[&[u8]],
    require_hardening: bool,
) -> Result<(), AuditViolation> {
    let mut has_zero_init = false;
    let mut has_stack_protector = false;
    let mut has_hardened = false;
    let mut i = 0;
    while i < flags.len() {
        let f = flags[i];
        if f == b"-Ofast"
            || f == b"-ffast-math"
            || f == b"-march=native"
            || f == b"--icf=all"
            || f == b"--crel"
            || f == b"-zcrel"
        {
            return Err(AuditViolation::ProhibitedOptOrBinaryFlag);
        }
        let is_bfdo = f == b"--bolt"
            || f == b"--propeller"
            || contains_bytes(f, b"-fbasic-block-sections")
            || contains_bytes(f, b"llvm-bolt");
        if is_bfdo && tier != TargetTier::StandardRiscv {
            return Err(AuditViolation::ProhibitedOptOrBinaryFlag);
        }
        if f == b"-ftrivial-auto-var-init=zero" {
            has_zero_init = true;
        }
        if f == b"-fstack-protector-strong" || f == b"-fstack-protector-all" {
            has_stack_protector = true;
        }
        if f == b"-fhardened" {
            has_hardened = true;
        }
        i += 1;
    }
    if require_hardening {
        match tier {
            TargetTier::StandardRiscv => {
                if !has_hardened && !(has_zero_init && has_stack_protector) {
                    return Err(AuditViolation::HardeningProfileMismatch);
                }
            }
            TargetTier::RiscvY | TargetTier::Cheriot => {
                if !has_zero_init || has_stack_protector {
                    return Err(AuditViolation::HardeningProfileMismatch);
                }
            }
        }
    }
    Ok(())
}

pub fn audit_cap_opt_rewrite(tier: TargetTier, rw: &CapOptRewrite) -> Result<(), AuditViolation> {
    if rw.synthesizes_inttoptr || rw.mixes_allocation_provenance || !rw.after_tag_preserved {
        return Err(AuditViolation::CapabilityProvenanceViolation);
    }
    let clen = match tier {
        TargetTier::StandardRiscv => 0u32,
        TargetTier::RiscvY => 16u32,
        TargetTier::Cheriot => 8u32,
    };
    if clen > 0 && rw.is_capability_copy && rw.copy_width_bytes < clen {
        return Err(AuditViolation::CapabilityProvenanceViolation);
    }
    if rw.after_base < rw.before_base
        || rw.after_top > rw.before_top
        || (rw.after_perms & !rw.before_perms) != 0
    {
        return Err(AuditViolation::SuperoptMetadataWeakened);
    }
    Ok(())
}

pub fn audit_cheriot_relaxation_and_libcalls(
    compartments: &[CheriotCompartmentBudget<'_>],
    libcalls: &[CheriotLibcallAudit<'_>],
) -> Result<(), AuditViolation> {
    if compartments.is_empty() {
        return Err(AuditViolation::EmptyRelationFailClosed);
    }
    let mut i = 0;
    while i < compartments.len() {
        let c = compartments[i];
        if c.mutable_globals_bytes > CHERIOT_CGP_BUDGET_BYTES && !c.cgp_waived {
            return Err(AuditViolation::CheriotBudgetExceeded);
        }
        if c.max_export_displacement >= CHERIOT_EXPORT_MAX_DISP_BYTES {
            return Err(AuditViolation::CheriotBudgetExceeded);
        }
        i += 1;
    }
    let mut j = 0;
    while j < libcalls.len() {
        let l = libcalls[j];
        if l.mutable_globals_bytes != 0 || !l.bypasses_switcher {
            return Err(AuditViolation::SharedLibMutableGlobalOrSwitcher);
        }
        j += 1;
    }
    Ok(())
}

pub fn audit_compartment_needs(
    declared_needs: &[&[u8]],
    granted_capabilities: &[&[u8]],
) -> Result<(), AuditViolation> {
    if !declared_needs.is_empty() && granted_capabilities.is_empty() {
        return Err(AuditViolation::UnauthorizedMmioOwner);
    }
    let mut i = 0;
    while i < declared_needs.len() {
        let mut ok = false;
        let mut j = 0;
        while j < granted_capabilities.len() {
            if declared_needs[i] == granted_capabilities[j] {
                ok = true;
                break;
            }
            j += 1;
        }
        if !ok {
            return Err(AuditViolation::UnauthorizedMmioOwner);
        }
        i += 1;
    }
    Ok(())
}

pub fn audit_malloc_key_trailing_zeros(malloc_key_bytes: &[u8]) -> Result<(), AuditViolation> {
    if malloc_key_bytes.len() < 20 {
        return Err(AuditViolation::NonZeroMallocKeyTrailingBytes);
    }
    let mut i = 4usize;
    while i < 20 {
        if malloc_key_bytes[i] != 0 {
            return Err(AuditViolation::NonZeroMallocKeyTrailingBytes);
        }
        i += 1;
    }
    Ok(())
}

pub fn audit_network_stack_valid(policy: &NetworkStackPolicy<'_>) -> Result<(), AuditViolation> {
    if policy.ethernet_mmio_owners.is_empty() || policy.sockets.is_empty() {
        return Err(AuditViolation::EmptyRelationFailClosed);
    }
    let mut i = 0;
    while i < policy.ethernet_mmio_owners.len() {
        let owner = policy.ethernet_mmio_owners[i];
        if owner != policy.firewall_owner && owner != policy.tcpip_owner {
            return Err(AuditViolation::NetworkStackPolicyViolation);
        }
        i += 1;
    }
    let mut s = 0;
    while s < policy.sockets.len() {
        let sock = policy.sockets[s];
        if !sock.sealed || sock.host.is_empty() || sock.port == 0 {
            return Err(AuditViolation::NetworkStackPolicyViolation);
        }
        let mut port_ok = false;
        let mut p = 0;
        while p < policy.allowed_ports.len() {
            if policy.allowed_ports[p] == sock.port {
                port_ok = true;
                break;
            }
            p += 1;
        }
        if !port_ok {
            return Err(AuditViolation::NetworkStackPolicyViolation);
        }
        s += 1;
    }
    Ok(())
}

pub fn audit_retrofit_profile(profile: &RetrofitPolicyProfile) -> Result<(), AuditViolation> {
    if profile.assumes_iso_cpp_safety_profiles {
        return Err(AuditViolation::InvalidRetrofitProfile);
    }
    if profile.claims_soundness_from_bug_finder && !profile.is_sound_mode {
        return Err(AuditViolation::InvalidRetrofitProfile);
    }
    if profile.abi_stable && profile.allow_signature_rewrites {
        return Err(AuditViolation::InvalidRetrofitProfile);
    }
    Ok(())
}

pub fn audit_rtos_invariants(state: &RtosGlobalState<'_>) -> Result<(), AuditViolation> {
    if state.board_devices.is_empty() || state.mmio_grants.is_empty() {
        return Err(AuditViolation::EmptyRelationFailClosed);
    }
    let mut i = 0;
    while i < state.mmio_grants.len() {
        let g = state.mmio_grants[i];
        let mut on_board = false;
        let mut b = 0;
        while b < state.board_devices.len() {
            let d = state.board_devices[b];
            if d.device == g.device && g.base >= d.base && g.base + g.size <= d.base + d.size {
                on_board = true;
                break;
            }
            b += 1;
        }
        if !on_board {
            return Err(AuditViolation::UnauthorizedMmioOwner);
        }
        if g.device == b"revoker" && g.compartment != b"allocator" {
            return Err(AuditViolation::UnauthorizedMmioOwner);
        }
        if (g.device == b"clint" || g.device == b"plic") && g.compartment != b"scheduler" {
            return Err(AuditViolation::UnauthorizedMmioOwner);
        }
        i += 1;
    }
    let mut quota_sum = 0u64;
    let mut q = 0;
    while q < state.malloc_quotas.len() {
        quota_sum = quota_sum.saturating_add(state.malloc_quotas[q]);
        q += 1;
    }
    if quota_sum > state.heap_size {
        return Err(AuditViolation::QuotaExceedsHeap);
    }
    let min_hazard = state.thread_count.saturating_mul(16);
    if state.thread_count == 0 || state.hazard_pointers_size < min_hazard {
        return Err(AuditViolation::InvalidHazardPointersSpan);
    }
    if state.allocator_epoch_size != 4 {
        return Err(AuditViolation::InvalidAllocatorEpochSize);
    }
    Ok(())
}

pub fn audit_rust_ffi_unwind(source: &[u8], panic_abort: bool) -> Result<(), AuditViolation> {
    let has_extern_c =
        contains_bytes(source, b"extern \"C\"") || contains_bytes(source, b":extern :c");
    if !has_extern_c || panic_abort {
        return Ok(());
    }
    let may_unwind = contains_bytes(source, b"panic!")
        || contains_bytes(source, b".unwrap()")
        || contains_bytes(source, b"(throw ");
    let caught = contains_bytes(source, b"catch_unwind");
    if may_unwind && !caught {
        return Err(AuditViolation::RustFfiUnwindRisk);
    }
    Ok(())
}

pub fn audit_sealed_object_abi(
    expected: &SealedLayout<'_>,
    actual: &SealedLayout<'_>,
) -> Result<(), AuditViolation> {
    if expected.name != actual.name
        || expected.size != actual.size
        || expected.align != actual.align
        || expected.field_offsets.len() != actual.field_offsets.len()
    {
        return Err(AuditViolation::SealedObjectAbiDrift);
    }
    let mut i = 0;
    while i < expected.field_offsets.len() {
        if expected.field_offsets[i] != actual.field_offsets[i] {
            return Err(AuditViolation::SealedObjectAbiDrift);
        }
        i += 1;
    }
    Ok(())
}

pub fn audit_sealing_header_type(
    sealing_type: u32,
    allowed_sw_perm_mask: u32,
) -> Result<(), AuditViolation> {
    let sw_bits = sealing_type & 0x7;
    if (sw_bits & !(allowed_sw_perm_mask & 0x7)) != 0 {
        return Err(AuditViolation::InvalidSealingHeaderBits);
    }
    Ok(())
}

pub fn audit_shared_library_imports(
    imports: &[(&[u8], &[u8], bool)],
    allowed_callers: &[&[u8]],
) -> Result<(), AuditViolation> {
    if imports.is_empty() || allowed_callers.is_empty() {
        return Err(AuditViolation::EmptyRelationFailClosed);
    }
    let mut i = 0;
    while i < imports.len() {
        let (caller, _lib, privileged) = imports[i];
        if privileged {
            let mut ok = false;
            let mut a = 0;
            while a < allowed_callers.len() {
                if allowed_callers[a] == caller {
                    ok = true;
                    break;
                }
                a += 1;
            }
            if !ok {
                return Err(AuditViolation::UnauthorizedSharedLibraryAccess);
            }
        }
        i += 1;
    }
    Ok(())
}

pub fn audit_stack_bounds_elision(site: &StackBoundsSite) -> Result<(), AuditViolation> {
    if !site.bounds_elided {
        return Ok(());
    }
    if site.escapes || site.dynamic_index || site.subobject_safe_field_addr {
        return Err(AuditViolation::UnsafeBoundsElision);
    }
    if site.write_before_read && !site.entry_block_dominates_init {
        return Err(AuditViolation::UnsafeBoundsElision);
    }
    Ok(())
}

pub fn audit_synthesized_permissions(
    actual: SynthesizedPerms,
    allowed: SynthesizedPerms,
) -> Result<(), AuditViolation> {
    if (actual.permits_load && !allowed.permits_load)
        || (actual.permits_store && !allowed.permits_store)
        || (actual.permits_load_mutable && !allowed.permits_load_mutable)
        || (actual.permits_load_store_capabilities && !allowed.permits_load_store_capabilities)
    {
        return Err(AuditViolation::InvalidSynthesizedPermissions);
    }
    Ok(())
}

fn contains_bytes(hay: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || needle.len() > hay.len() {
        return false;
    }
    let mut i = 0usize;
    while i + needle.len() <= hay.len() {
        if &hay[i..i + needle.len()] == needle {
            return true;
        }
        i += 1;
    }
    false
}

pub fn sha256(data: &[u8]) -> [u8; 32] {
    cap_kernel::inspect::sha256(data)
}

pub fn structural_export_matches(mangled: &[u8], expected_stem: &[u8]) -> bool {
    if mangled.is_empty() || expected_stem.is_empty() {
        return false;
    }
    if mangled == expected_stem {
        return true;
    }
    let sym = if mangled.starts_with(b"__export_") {
        let rest = &mangled[9..];
        let mut found = None;
        let mut k = 0;
        while k + 2 < rest.len() {
            if rest[k] == b'_'
                && rest[k + 1] == b'_'
                && (rest[k + 2] == b'Z' || rest[k + 2] == b'R')
            {
                found = Some(&rest[k + 1..]);
                break;
            }
            k += 1;
        }
        if let Some(s) = found {
            s
        } else {
            let mut u = 0;
            while u < rest.len() && rest[u] != b'_' {
                u += 1;
            }
            if u + 1 < rest.len() {
                &rest[u + 1..]
            } else {
                rest
            }
        }
    } else {
        mangled
    };
    if sym == expected_stem {
        return true;
    }
    if sym.starts_with(b"_Z") || sym.starts_with(b"_R") {
        let mut pos = 2usize;
        while pos < sym.len() {
            if sym[pos].is_ascii_digit() {
                let mut len = 0usize;
                let mut p = pos;
                while p < sym.len() && sym[p].is_ascii_digit() {
                    len = len
                        .saturating_mul(10)
                        .saturating_add((sym[p] - b'0') as usize);
                    p += 1;
                }
                if len == expected_stem.len()
                    && p + len <= sym.len()
                    && &sym[p..p + len] == expected_stem
                {
                    return true;
                }
                if p + len <= sym.len() && len > 0 {
                    pos = p + len;
                    continue;
                }
            }
            pos += 1;
        }
    }
    false
}

pub fn verify_dynamic_trace(trace: &DynamicCapTrace) -> Result<(), AuditViolation> {
    if !trace.sealed || trace.otype != trace.expected_otype {
        return Err(AuditViolation::UnauthorizedMmioOwner);
    }
    if (trace.perms & trace.forbidden_perms) != 0 {
        return Err(AuditViolation::UnauthorizedMmioOwner);
    }
    if (trace.delegated_reg_mask & !trace.allowed_reg_mask) != 0 {
        return Err(AuditViolation::UnauthorizedMmioOwner);
    }
    Ok(())
}

pub fn verify_elf_against_facts_digest(
    elf_section_bytes: &[u8],
    facts_sha256: &[u8; 32],
) -> Result<(), AuditViolation> {
    if &sha256(elf_section_bytes) != facts_sha256 {
        return Err(AuditViolation::ElfFactsDigestMismatch);
    }
    Ok(())
}
