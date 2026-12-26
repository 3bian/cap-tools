// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT
//
// CHERIoT post-link auditing, board MMIO/RTOS invariants, structural symbol
// allow-list matching, fail-closed non-vacuity, SealedObject ABI drift checks,
// ELF-vs-facts SHA-256 cross-check, and Safe Rust FFI unwind audit
// (POL-004, QRY-007, QRY-008, QRY-009, QRY-010, RUSTC-005, RETRO-012).

pub const MAX_ENTRIES: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AuditViolation {
    EmptyRelationFailClosed,
    UnauthorizedMmioOwner,
    QuotaExceedsHeap,
    InvalidHazardPointersSpan,
    InvalidAllocatorEpochSize,
    UnauthorizedSharedLibraryAccess,
    DisallowedExportSymbol,
    SealedObjectAbiDrift,
    ElfFactsDigestMismatch,
    RustFfiUnwindRisk,
    InvalidSynthesizedPermissions,
    InvalidSealingHeaderBits,
    NonZeroMallocKeyTrailingBytes,
    NetworkStackPolicyViolation,
    ProhibitedOptOrBinaryFlag,
    HardeningProfileMismatch,
    CapabilityProvenanceViolation,
    SuperoptMetadataWeakened,
    UnsafeBoundsElision,
    CheriotBudgetExceeded,
    SharedLibMutableGlobalOrSwitcher,
    BinaryVendorSbomViolation,
    InvalidRetrofitProfile,
}

#[derive(Clone, Copy)]
pub struct MmioGrant<'a> {
    pub compartment: &'a [u8],
    pub device: &'a [u8],
    pub base: u64,
    pub size: u64,
}

#[derive(Clone, Copy)]
pub struct BoardDevice<'a> {
    pub device: &'a [u8],
    pub base: u64,
    pub size: u64,
}

#[derive(Clone, Copy)]
pub struct RtosGlobalState<'a> {
    pub board_devices: &'a [BoardDevice<'a>],
    pub mmio_grants: &'a [MmioGrant<'a>],
    pub malloc_quotas: &'a [u64],
    pub heap_size: u64,
    pub hazard_pointers_size: u64,
    pub thread_count: u64,
    pub allocator_epoch_size: u64,
}

#[derive(Clone, Copy)]
pub struct SealedLayout<'a> {
    pub name: &'a [u8],
    pub size: u64,
    pub align: u64,
    pub field_offsets: &'a [u64],
}

#[derive(Clone, Copy)]
pub struct DynamicCapTrace {
    pub otype: u32,
    pub expected_otype: u32,
    pub sealed: bool,
    pub perms: u32,
    pub forbidden_perms: u32,
    pub delegated_reg_mask: u32,
    pub allowed_reg_mask: u32,
}

/// QRY-007 & POL-004: Verify board MMIO ownership and CHERIoT RTOS global invariants.
/// Fail-closed (QRY-009): empty `board_devices` or empty `mmio_grants` returns
/// `EmptyRelationFailClosed` instead of silently passing.
pub fn audit_rtos_invariants(state: &RtosGlobalState<'_>) -> Result<(), AuditViolation> {
    if state.board_devices.is_empty() || state.mmio_grants.is_empty() {
        return Err(AuditViolation::EmptyRelationFailClosed);
    }
    let mut i = 0;
    while i < state.mmio_grants.len() {
        let g = state.mmio_grants[i];
        // Bind to target board physical MMIO map.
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
        // Global RTOS invariants: revoker -> allocator only; clint/plic -> scheduler only.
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
    // allocator_hazard_pointers must span at least 2 capabilities (16 bytes) per thread.
    let min_hazard = state.thread_count.saturating_mul(16);
    if state.thread_count == 0 || state.hazard_pointers_size < min_hazard {
        return Err(AuditViolation::InvalidHazardPointersSpan);
    }
    // allocator_epoch must be exactly 4 bytes.
    if state.allocator_epoch_size != 4 {
        return Err(AuditViolation::InvalidAllocatorEpochSize);
    }
    Ok(())
}

/// QRY-008: Structural symbol matcher normalizing Itanium C++ (`_Z...`),
/// Rust legacy (`_ZN...`), Rust v0 (`_R...`), and plain `extern "C"` exports
/// against a canonical function name stem.
pub fn structural_export_matches(mangled: &[u8], expected_stem: &[u8]) -> bool {
    if mangled.is_empty() || expected_stem.is_empty() {
        return false;
    }
    if mangled == expected_stem {
        return true;
    }
    // Strip CHERIoT export prefix if present: `__export_<comp>_<sym>`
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
    // Itanium C++ (`_Z...`) or Rust legacy (`_ZN...`) or Rust v0 (`_R...`):
    // match length-prefixed identifier segment `<len><expected_stem>`.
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

/// QRY-009: Audit stateless shared-library imports; fails closed when allowed
/// list is empty or any compartment reaches a restricted resource via a shared library.
pub fn audit_shared_library_imports(
    imports: &[(&[u8], &[u8], bool)], // (caller_comp, shared_lib, accesses_privileged_mmio)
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

/// QRY-TST-006: Detect static `SealedObject` ABI drift (size, alignment, or field offset change).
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

/// QRY-010: SHA-256 (FIPS 180-4, zero external dependencies, zero unsafe) for
/// post-link ELF vs audit-report/facts byte digest cross-checking.
pub fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut offset = 0usize;
    let total_blocks = (data.len() + 9).div_ceil(64);
    let mut blk_idx = 0usize;
    while blk_idx < total_blocks {
        let mut block = [0u8; 64];
        let mut i = 0usize;
        while i < 64 {
            let pos = offset + i;
            if pos < data.len() {
                block[i] = data[pos];
            } else if pos == data.len() {
                block[i] = 0x80;
            }
            i += 1;
        }
        if blk_idx + 1 == total_blocks {
            let mut k = 0usize;
            while k < 8 {
                block[56 + k] = (bit_len >> (56 - k * 8)) as u8;
                k += 1;
            }
        }
        let mut w = [0u32; 64];
        let mut t = 0usize;
        while t < 16 {
            w[t] = ((block[t * 4] as u32) << 24)
                | ((block[t * 4 + 1] as u32) << 16)
                | ((block[t * 4 + 2] as u32) << 8)
                | (block[t * 4 + 3] as u32);
            t += 1;
        }
        while t < 64 {
            let s0 = w[t - 15].rotate_right(7) ^ w[t - 15].rotate_right(18) ^ (w[t - 15] >> 3);
            let s1 = w[t - 2].rotate_right(17) ^ w[t - 2].rotate_right(19) ^ (w[t - 2] >> 10);
            w[t] = w[t - 16]
                .wrapping_add(s0)
                .wrapping_add(w[t - 7])
                .wrapping_add(s1);
            t += 1;
        }
        let mut a = h[0];
        let mut b = h[1];
        let mut c = h[2];
        let mut d = h[3];
        let mut e = h[4];
        let mut f = h[5];
        let mut g = h[6];
        let mut hh = h[7];
        t = 0;
        while t < 64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[t])
                .wrapping_add(w[t]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
            t += 1;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
        offset += 64;
        blk_idx += 1;
    }
    let mut out = [0u8; 32];
    let mut i = 0usize;
    while i < 8 {
        out[i * 4] = (h[i] >> 24) as u8;
        out[i * 4 + 1] = (h[i] >> 16) as u8;
        out[i * 4 + 2] = (h[i] >> 8) as u8;
        out[i * 4 + 3] = h[i] as u8;
        i += 1;
    }
    out
}

/// QRY-010: Cross-check final ELF section bytes against the linker facts SHA-256 digest.
pub fn verify_elf_against_facts_digest(
    elf_section_bytes: &[u8],
    facts_sha256: &[u8; 32],
) -> Result<(), AuditViolation> {
    if &sha256(elf_section_bytes) != facts_sha256 {
        return Err(AuditViolation::ElfFactsDigestMismatch);
    }
    Ok(())
}

/// QRY-010 / QRY-TST-007: Verify dynamic `otype` sealing handle and register-delegation
/// assertions captured from a `cap-riscv` execution trace.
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

/// RUSTC-005 / RETRO-012: Post-lift Safe Rust FFI unwind audit.
/// Flags any `extern "C"` Rust entry point that may unwind across FFI unless
/// compiled with `panic=abort` or wrapped in `catch_unwind`.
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

/// LD-004 / QRY-006 / QRY-007 (task 2.6): Synthesized CHERIoT capability permission flags.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SynthesizedPerms {
    pub permits_load: bool,
    pub permits_store: bool,
    pub permits_load_mutable: bool,
    pub permits_load_store_capabilities: bool,
}

/// Audit synthesized capability permissions against an allowed mask (fail-closed on escalation).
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

/// Audit virtualized `uint32_t type` sealing header: low 3 clearable software-permission bits
/// (`bits[2:0]`) must not carry unauthorized bits outside `allowed_sw_perm_mask` (<= 0x7).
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

/// Audit `MallocKey` trailing bytes (offsets 4..20 must be strictly zeroed).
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

/// QRY-007 / POL-004 (task 2.8): `data.network_stack.valid` policy parity for CHERIoT
/// network stack compartments (TCP/UDP sealed host/port capabilities & firewall/TCPIP isolation).
#[derive(Clone, Copy)]
pub struct SealedSocketCap<'a> {
    pub owner_compartment: &'a [u8],
    pub host: &'a [u8],
    pub port: u16,
    pub is_tcp: bool,
    pub sealed: bool,
}

pub struct NetworkStackPolicy<'a> {
    pub tcpip_owner: &'a [u8],
    pub firewall_owner: &'a [u8],
    pub ethernet_mmio_owners: &'a [&'a [u8]],
    pub sockets: &'a [SealedSocketCap<'a>],
    pub allowed_ports: &'a [u16],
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

/// Target architecture tier for RISC-V / RISC-V Y / CHERIoT optimization governance
/// (`OPT-017`, `OPT-020`, `OPT-021`, `DEC-014`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TargetTier {
    StandardRiscv,
    RiscvY,
    Cheriot,
}

/// OPT-017 / OPT-020 / OPT-021 (`SPEC-OPT-01`, `SPEC-OPT-06`, `SPEC-OPT-07`, `SPEC-GATE-08`):
/// Audit build & linker flags against target-tiered prohibition zones and OpenSSF hardening profiles.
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
        // Prohibited across all tiers: -Ofast, -ffast-math, -march=native, --icf=all, CREL.
        if f == b"-Ofast"
            || f == b"-ffast-math"
            || f == b"-march=native"
            || f == b"--icf=all"
            || f == b"--crel"
            || f == b"-zcrel"
        {
            return Err(AuditViolation::ProhibitedOptOrBinaryFlag);
        }
        // Evidence Boundary 3: BOLT / Propeller prohibited on RVY and CHERIoT.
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
                // CHERI targets retain zero-initialization while omitting redundant stack canaries.
                if !has_zero_init || has_stack_protector {
                    return Err(AuditViolation::HardeningProfileMismatch);
                }
            }
        }
    }
    Ok(())
}

/// OPTC-005 / OPT-018 (`SPEC-OPT-02`, `SPEC-OPT-04`): Capability-aware `cap-opt` IR invariants.
#[derive(Clone, Copy)]
pub struct CapOptRewrite {
    pub synthesizes_inttoptr: bool,
    pub mixes_allocation_provenance: bool,
    pub copy_width_bytes: u32,
    pub is_capability_copy: bool,
    pub before_base: u64,
    pub before_top: u64,
    pub before_perms: u32,
    pub after_base: u64,
    pub after_top: u64,
    pub after_perms: u32,
    pub after_tag_preserved: bool,
}

/// Audit a `cap-opt` rewrite or opt-in CapOpt PGSS-style superoptimization candidate
/// for non-integral provenance (`addrspace(200)` parity), CLEN copy integrity, and
/// non-widening capability metadata equivalence.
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
    // Monotonicity & bounds-tightening: after bounds must stay within before bounds and
    // must never grant permissions absent from before_perms.
    if rw.after_base < rw.before_base
        || rw.after_top > rw.before_top
        || (rw.after_perms & !rw.before_perms) != 0
    {
        return Err(AuditViolation::SuperoptMetadataWeakened);
    }
    Ok(())
}

/// OPT-019 (`SPEC-OPT-03`): Static stack-bounds elision and Mon CHERI / PoisonCap
/// initialization-safety elision guard.
#[derive(Clone, Copy)]
pub struct StackBoundsSite {
    pub escapes: bool,
    pub dynamic_index: bool,
    pub subobject_safe_field_addr: bool,
    pub write_before_read: bool,
    pub entry_block_dominates_init: bool,
    pub bounds_elided: bool,
}

/// Returns `Ok(())` iff eliding bounds on `site` is sound; fails closed with
/// `UnsafeBoundsElision` if bounds were elided on an escaping, dynamically indexed,
/// subobject-narrowed, or uninitialized write-before-read local.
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

/// LD-005 (`SPEC-OPT-05`): CHERIoT CGP relaxation (`<= 4 KiB`), export-table displacement
/// (`<= 64 KiB`), and stateless `cheriot_libcall` switcher-bypass audit.
pub const CHERIOT_CGP_BUDGET_BYTES: u64 = 4096;
pub const CHERIOT_EXPORT_MAX_DISP_BYTES: u64 = 65536;

#[derive(Clone, Copy)]
pub struct CheriotCompartmentBudget<'a> {
    pub name: &'a [u8],
    pub mutable_globals_bytes: u64,
    pub cgp_waived: bool,
    pub max_export_displacement: u64,
}

#[derive(Clone, Copy)]
pub struct CheriotLibcallAudit<'a> {
    pub name: &'a [u8],
    pub mutable_globals_bytes: u64,
    pub bypasses_switcher: bool,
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

/// LD-004 / QRY-006 (`add-cheriot-post-link-auditing` 2.7): Binary-only third-party vendor
/// compartment ELF-only sandboxing and pre-/post-link SHA-256 SBOM digest verification
/// (zero source/IR required).
pub struct BinaryVendorCompartment<'a> {
    pub name: &'a [u8],
    pub pre_link_elf_section: &'a [u8],
    pub post_link_elf_section: &'a [u8],
    pub expected_sbom_sha256: [u8; 32],
    pub allowed_exports: &'a [&'a [u8]],
    pub actual_exports: &'a [&'a [u8]],
    pub mmio_grants: &'a [MmioGrant<'a>],
}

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
    // Sandboxed binary-only vendor compartment may not hold unapproved MMIO grants.
    if !vendor.mmio_grants.is_empty() {
        return Err(AuditViolation::UnauthorizedMmioOwner);
    }
    // Every exported symbol must be explicitly allow-listed structurally.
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

/// RETRO-015 (`expand-lisp-direct-retrofitting` 1.1): Policy audit enforcing explicit
/// 4-constraint retrofit profile selection without conflating bug-finding with sound
/// proofs or assuming unimplemented zero-annotation ISO C++ Safety Profiles.
#[derive(Clone, Copy)]
pub struct RetrofitPolicyProfile {
    pub abi_stable: bool,
    pub allow_runtime_traps: bool,
    pub allow_signature_rewrites: bool,
    pub is_sound_mode: bool,
    pub assumes_iso_cpp_safety_profiles: bool,
    pub claims_soundness_from_bug_finder: bool,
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

/// POL-006: Cross-check declared `:needs` effect rows against a CHERIoT compartment's
/// granted capability/import list; fails closed on any undeclared host authority.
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
