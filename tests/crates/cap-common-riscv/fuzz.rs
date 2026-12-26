// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_riscv::capability::cheriot::Capability as Cheriot;
use cap_common_riscv::capability::y::{Capability as Y, Permissions as YPerms, PointerMode};

struct Rng {
    state: u64,
}

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn next_u32(&mut self) -> u32 {
        self.next_u64() as u32
    }

    fn next_bool(&mut self) -> bool {
        self.next_u64() & 1 != 0
    }

    fn biased_u32(&mut self) -> u32 {
        let mode = self.next_u64() & 7;
        match mode {
            0 => {
                let k = (self.next_u64() & 31) as u32;
                let base = 1u32 << k;
                let delta = (self.next_u64() % 5) as u32;
                base.wrapping_add(delta).wrapping_sub(2)
            }
            1 => {
                let e = (self.next_u64() % 16) as u32;
                let m = 510u32 + (self.next_u64() % 5) as u32;
                let jitter = (self.next_u64() % 5) as u32;
                m.wrapping_shl(e).wrapping_add(jitter).wrapping_sub(2)
            }
            2 => {
                const EDGES: [u32; 12] = [
                    0,
                    1,
                    2,
                    511,
                    512,
                    513,
                    0x007f_c000,
                    0x0080_0000,
                    0x0100_0000,
                    0x7fff_ffff,
                    0x8000_0000,
                    u32::MAX,
                ];
                let idx = (self.next_u64() as usize) % EDGES.len();
                let jitter = (self.next_u64() % 5) as u32;
                EDGES[idx].wrapping_add(jitter).wrapping_sub(2)
            }
            3 => {
                let e = (self.next_u64() % 25) as u32;
                (self.next_u32() & 0x3ff).wrapping_shl(e)
            }
            _ => self.next_u32(),
        }
    }

    fn biased_u64(&mut self) -> u64 {
        let mode = self.next_u64() & 7;
        match mode {
            0 => {
                let k = (self.next_u64() & 63) as u32;
                let base = 1u64 << k;
                let delta = self.next_u64() % 5;
                base.wrapping_add(delta).wrapping_sub(2)
            }
            1 => {
                let e = (self.next_u64() % 53) as u32;
                let m = match self.next_u64() & 3 {
                    0 => 0x0fffu64 + (self.next_u64() % 4),
                    1 => 0x1ffeu64 + (self.next_u64() % 4),
                    2 => 0x3ffeu64 + (self.next_u64() % 4),
                    _ => self.next_u64() & 0x3fff,
                };
                let jitter = self.next_u64() % 5;
                m.wrapping_shl(e).wrapping_add(jitter).wrapping_sub(2)
            }
            2 => {
                const EDGES: [u64; 14] = [
                    0,
                    1,
                    2,
                    0x0fff,
                    0x1000,
                    0x1fff,
                    0x2000,
                    0x3fff,
                    0x4000,
                    1u64 << 52,
                    1u64 << 55,
                    0x7fff_ffff_ffff_ffff,
                    0x8000_0000_0000_0000,
                    u64::MAX,
                ];
                let idx = (self.next_u64() as usize) % EDGES.len();
                let jitter = self.next_u64() % 5;
                EDGES[idx].wrapping_add(jitter).wrapping_sub(2)
            }
            3 => {
                let e = (self.next_u64() % 56) as u32;
                (self.next_u64() & 0x7ff).wrapping_shl(e)
            }
            _ => self.next_u64(),
        }
    }
}

fn sail_cheriot_bounds(address: u32, e: u32, b: u16, t: u16) -> (u64, u64) {
    let a = u64::from(address);
    let b = u64::from(b);
    let t = u64::from(t);
    let a_mid = (a >> e) & 0x1ff;
    let a_hi: i64 = if a_mid < b { 1 } else { 0 };
    let t_hi: i64 = if t < b { 1 } else { 0 };
    let c_b: i64 = -a_hi;
    let c_t: i64 = t_hi - a_hi;
    let a_top: i64 = (a >> (e + 9)) as i64;
    let base_hi = a_top.wrapping_add(c_b) as u64;
    let top_hi = a_top.wrapping_add(c_t) as u64;
    let base = ((base_hi.wrapping_shl(e + 9)) | (b << e)) & 0xffff_ffff;
    let top = ((top_hi.wrapping_shl(e + 9)) | (t << e)) & 0x1_ffff_ffff;
    (base, top)
}

fn sail_cheriot_set_bounds(base: u32, length: u32) -> (bool, u32, u16, u16) {
    let ext_base = u64::from(base);
    let top = ext_base + u64::from(length);
    let len_hi = length >> 9;
    let e = if len_hi == 0 {
        0
    } else {
        32 - len_hi.leading_zeros()
    };
    let mut e_sat = if e > 14 { 24 } else { e };

    let mut b_val = (ext_base >> e_sat) & 0x3ff;
    let mut t_val = (top >> e_sat) & 0x3ff;
    let mut mask_lo = (1u64 << e_sat) - 1;
    let mut lost_top = (top & mask_lo) != 0;
    if lost_top {
        t_val = (t_val + 1) & 0x3ff;
    }

    if ((t_val.wrapping_sub(b_val)) & 0x3ff) > 0x1ff {
        e_sat = if e_sat < 14 { e_sat + 1 } else { 24 };
        b_val = (ext_base >> e_sat) & 0x3ff;
        t_val = (top >> e_sat) & 0x3ff;
        mask_lo = (1u64 << e_sat) - 1;
        lost_top = (top & mask_lo) != 0;
        if lost_top {
            t_val = (t_val + 1) & 0x3ff;
        }
    }

    let lost_base = (ext_base & mask_lo) != 0;
    let exact = !(lost_base || lost_top);
    (exact, e_sat, (b_val & 0x1ff) as u16, (t_val & 0x1ff) as u16)
}

fn sail_cheriot_set_bounds_round_down(base: u32, length: u32) -> (u32, u16, u16) {
    let top = u64::from(base) + u64::from(length);
    let len_hi = length >> 9;
    let e_l = if len_hi == 0 {
        0
    } else {
        32 - len_hi.leading_zeros()
    };
    let e_b = if base == 0 { 32 } else { base.trailing_zeros() };
    let e = e_l.min(e_b).min(14);
    let b = ((u64::from(base) >> e) & 0x1ff) as u16;
    let t = if e_l > e_b || e_l > 14 {
        b.wrapping_sub(1) & 0x1ff
    } else {
        ((top >> e_l) & 0x1ff) as u16
    };
    (e, b, t)
}

fn sail_cheriot_repr_mask(length: u32) -> u32 {
    let (_, e, _, _) = sail_cheriot_set_bounds(0, length);
    if e >= 32 { 0 } else { u32::MAX << e }
}

fn sail_cheriot_repr_len(length: u32) -> u32 {
    let m = sail_cheriot_repr_mask(length);
    length.wrapping_add(!m) & m
}

fn sail_cheriot_and_perms(cap: Cheriot, mask: u32) -> Cheriot {
    let mask = mask & 0xfff;
    let perm_global = 1u32;
    let clear = cap.is_sealed() && (mask | perm_global) != 0xfff;
    cap.cleared_if(clear)
        .with_permissions(cap.permissions() & mask)
        .normalized()
}

fn sail_cheriot_seal(cap: Cheriot, auth: Cheriot) -> Cheriot {
    let otype = auth.address;
    let (auth_base, auth_top) = sail_cheriot_bounds(
        auth.address,
        auth.exponent,
        auth.base_mantissa,
        auth.top_mantissa,
    );
    let permitted_otype = if cap.execute {
        otype >= 1 && otype <= 7
    } else {
        otype >= 9 && otype <= 15
    };
    let permitted = auth.tag
        && !auth.is_sealed()
        && auth.seal
        && u64::from(otype) >= auth_base
        && u64::from(otype) < auth_top
        && permitted_otype;
    cap.cleared_if(cap.is_sealed())
        .sealed_as(otype & 0xf)
        .cleared_if(!permitted)
}

fn sail_cheriot_unseal(cap: Cheriot, auth: Cheriot) -> Cheriot {
    let (auth_base, auth_top) = sail_cheriot_bounds(
        auth.address,
        auth.exponent,
        auth.base_mantissa,
        auth.top_mantissa,
    );
    let otype = u64::from(cap.object_type);
    let permitted = auth.tag
        && cap.is_sealed()
        && !auth.is_sealed()
        && otype >= auth_base
        && otype < auth_top
        && auth.unseal;
    let mut out = cap.unsealed();
    out.global = cap.global && auth.global;
    out.cleared_if(!permitted)
}

fn sail_y_extract_fields(metadata: u64) -> (bool, i32, u64, u64, bool) {
    let ef = (metadata >> 26) & 1;
    let t_hi9 = (metadata >> 17) & 0x1ff;
    let te = (metadata >> 14) & 7;
    let b_hi11 = (metadata >> 3) & 0x7ff;
    let be = metadata & 7;

    let (e, b, t_lo12, l_msb, ie) = if ef == 1 {
        let b = (b_hi11 << 3) | be;
        let t_lo = (t_hi9 << 3) | te;
        (0i32, b, t_lo, 0u64, false)
    } else {
        let e = 52i32 - ((te << 3) | be) as i32;
        let b = b_hi11 << 3;
        let t_lo = t_hi9 << 3;
        (e, b, t_lo, 1u64, true)
    };

    let l_cout = u64::from(t_lo12 < (b & 0xfff));
    let t_top2 = ((b >> 12) + l_cout + l_msb) & 3;
    let t = (t_top2 << 12) | t_lo12;

    let malformed_msb = (e == 52 && b != 0) || (e == 51 && ((b >> 13) & 1) != 0);
    let malformed_lsb = e < 0;
    let bounds_malformed = ie && (malformed_msb || malformed_lsb);

    (ie, e, b, t, bounds_malformed)
}

fn sail_y_perms_valid(bits9: u64) -> bool {
    let p = (bits9 & 1) != 0;
    let c = ((bits9 >> 1) & 1) != 0;
    let w = ((bits9 >> 2) & 1) != 0;
    let r = ((bits9 >> 3) & 1) != 0;
    let x = ((bits9 >> 4) & 1) != 0;
    let asr = ((bits9 >> 5) & 1) != 0;
    let lm = ((bits9 >> 6) & 1) != 0;
    let lg = ((bits9 >> 7) & 1) != 0;
    let sl = ((bits9 >> 8) & 1) != 0;

    (!asr || x) && (!c || r || w) && (!p || x) && (!sl || (c && w)) && (!(lg || lm) || (c && r))
}

fn sail_y_is_malformed(metadata: u64) -> bool {
    let reserved_bad = (metadata & ((0x7fu64 << 53) | (0x7fffu64 << 28))) != 0;
    let perms_bad = !sail_y_perms_valid((metadata >> 44) & 0x1ff);
    let (_, _, _, _, bounds_bad) = sail_y_extract_fields(metadata);
    reserved_bad || perms_bad || bounds_bad
}

fn sail_y_bounds(metadata: u64, address: u64) -> Option<(u64, u128)> {
    if sail_y_is_malformed(metadata) {
        return None;
    }
    let (_, e, b, t, _) = sail_y_extract_fields(metadata);
    let e_u = e as u32;
    let a = u128::from(address);
    let a_mid = ((a >> e_u) as u64) & 0x3fff;
    let r = b.wrapping_sub(1 << 12) & 0x3fff;
    let a_hi: i128 = if a_mid < r { 1 } else { 0 };
    let b_hi: i128 = if b < r { 1 } else { 0 };
    let t_hi: i128 = if t < r { 1 } else { 0 };
    let c_b = b_hi - a_hi;
    let c_t = t_hi - a_hi;
    let a_top = (a >> (e_u + 14)) as i128;

    let mask65 = (1u128 << 65) - 1;
    let base_full = ((((a_top + c_b) as u128) << (e_u + 14)) | (u128::from(b) << e_u)) & mask65;
    let mut top = ((((a_top + c_t) as u128) << (e_u + 14)) | (u128::from(t) << e_u)) & mask65;

    let base_msb = (base_full >> 63) & 1;
    let top_2 = (top >> 63) & 3;
    if e < 51 && ((top_2.wrapping_sub(base_msb)) & 3) >= 2 {
        top ^= 1u128 << 64;
    }
    Some(((base_full & u128::from(u64::MAX)) as u64, top))
}

fn sail_y_set_bounds(base: u64, top: u128) -> (bool, u64) {
    let mask65 = (1u128 << 65) - 1;
    let ext_base = u128::from(base);
    let length = top.wrapping_sub(ext_base) & mask65;
    let hi = (length >> 13) as u64;
    let clz52 = hi.leading_zeros() as i32 - 12;
    let mut e = 52 - clz52;
    let ie = e != 0 || ((length >> 12) & 1) == 1;

    if !ie {
        let b = base & 0x3fff;
        let t = (top as u64) & 0xfff;
        let ebt = (1u64 << 26) | (t << 14) | b;
        return (true, ebt);
    }

    let shift = e as u32 + 3;
    let mask_lo = (1u128 << shift) - 1;
    let mut lost_base = (ext_base & mask_lo) != 0;
    let mut lost_top = (top & mask_lo) != 0;
    let mut b_ie = ((ext_base >> shift) as u64) & 0x7ff;
    let mut t_ie = ((top >> shift) as u64) & 0x7ff;
    if lost_top {
        t_ie = (t_ie + 1) & 0x7ff;
    }
    let len_ie = t_ie.wrapping_sub(b_ie) & 0x7ff;
    if (len_ie >> 10) & 1 == 1 {
        lost_base = lost_base || (b_ie & 1) == 1;
        lost_top = lost_top || (t_ie & 1) == 1;
        b_ie = ((ext_base >> (shift + 1)) as u64) & 0x7ff;
        t_ie = (((top >> (shift + 1)) as u64) & 0x7ff).wrapping_add(u64::from(lost_top)) & 0x7ff;
        e = if e < 52 { e + 1 } else { 52 - 63 };
    }

    let enc_e = ((52 - e) as u32 as u64) & 0x3f;
    let te = (enc_e >> 3) & 7;
    let be = enc_e & 7;
    let ebt = ((t_ie & 0x1ff) << 17) | (te << 14) | (b_ie << 3) | be;
    (!(lost_base || lost_top), ebt)
}

fn sail_y_repr_mask(length: u64) -> u64 {
    let (_, ebt) = sail_y_set_bounds(0, u128::from(length));
    let (ie, e, _, _, _) = sail_y_extract_fields(ebt);
    if ie {
        !((1u64 << (e as u32 + 3)) - 1)
    } else {
        u64::MAX
    }
}

fn sail_y_repr_len(length: u64) -> u64 {
    let m = sail_y_repr_mask(length);
    length.wrapping_add(!m) & m
}

#[test]
fn cheriot_exhaustive_permissions_and_otypes() {
    for cperms in 0u64..64 {
        for cotype in 0u64..8 {
            for reserved in 0u64..2 {
                for tag in [false, true] {
                    let bits =
                        (reserved << 63) | (cperms << 57) | (cotype << 54) | 0x0002_0000_1234;
                    let cap = Cheriot::decode(tag, bits);
                    assert_eq!(cap.tag, tag);
                    assert_eq!(
                        cap.encode(),
                        bits,
                        "round-trip failed for bits={bits:#018x}"
                    );

                    assert!(cap.normalized() == cap);

                    if cotype == 0 {
                        assert_eq!(cap.object_type, 0);
                        assert!(!cap.is_sealed());
                    } else if cap.execute {
                        assert_eq!(cap.object_type, cotype as u32);
                        assert!(cap.is_sealed());
                    } else {
                        assert_eq!(cap.object_type, (cotype | 8) as u32);
                        assert!(cap.is_sealed());
                    }

                    assert_eq!(
                        cap.forward_sentry(),
                        cap.object_type >= 1 && cap.object_type <= 3
                    );
                    assert_eq!(cap.forward_inherit_sentry(), cap.object_type == 1);
                    assert_eq!(
                        cap.backward_sentry(),
                        cap.object_type == 4 || cap.object_type == 5
                    );

                    let restored = cap.with_permissions(cap.permissions());
                    assert_eq!(restored.permissions(), cap.permissions());
                    assert_eq!(restored.encode(), bits);
                }
            }
        }
    }
}

#[test]
fn cheriot_exhaustive_exponents_and_band_gap() {
    let mantissas: [u64; 8] = [0, 1, 2, 0x7f, 0x80, 0x100, 0x1fe, 0x1ff];
    let addrs: [u32; 10] = [
        0,
        1,
        0x1ff,
        0x200,
        0x0080_0000,
        0x7fff_ffff,
        0x8000_0000,
        0xffff_fe00,
        0xffff_fffe,
        u32::MAX,
    ];
    for ce in 0u64..16 {
        let expected_e = if ce == 15 { 24 } else { ce as u32 };
        for &b in &mantissas {
            for &t in &mantissas {
                for &addr in &addrs {
                    let bits = (ce << 50) | (t << 41) | (b << 32) | u64::from(addr);
                    let cap = Cheriot::decode(true, bits);
                    assert_eq!(cap.exponent, expected_e);
                    assert_eq!(cap.encode(), bits);
                    let got = cap.bounds();
                    let (ref_base, ref_top) =
                        sail_cheriot_bounds(addr, expected_e, b as u16, t as u16);
                    assert_eq!(
                        (got.base, got.top),
                        (ref_base, ref_top),
                        "bounds mismatch ce={ce} b={b:#x} t={t:#x} addr={addr:#x}"
                    );
                }
            }
        }
    }

    let root = Cheriot::memory_root();
    let mut lengths: Vec<u32> = (0u32..=1024).collect();
    for e in 0u32..=14 {
        for m in 509u32..=515 {
            let v = m.wrapping_shl(e);
            for d in 0u32..=4 {
                lengths.push(v.wrapping_add(d).wrapping_sub(2));
            }
        }
    }
    let mut v = 0x007f_0000u32;
    while v <= 0x0081_0000 {
        lengths.push(v);
        lengths.push(v.wrapping_add(1));
        lengths.push(v.wrapping_sub(1));
        v += 0x400;
    }
    for d in 0u32..=64 {
        lengths.push(u32::MAX - d);
    }

    let bases: [u32; 9] = [
        0,
        1,
        7,
        0x100,
        0x3fff,
        0x4000,
        0x007f_ffff,
        0x8000_0000,
        u32::MAX - 16,
    ];

    for &len in &lengths {
        let mask = Cheriot::representable_mask(len);
        let rlen = Cheriot::representable_length(len);
        assert_eq!(
            mask,
            sail_cheriot_repr_mask(len),
            "cram mismatch len={len:#x}"
        );
        assert_eq!(
            rlen,
            sail_cheriot_repr_len(len),
            "crrl mismatch len={len:#x}"
        );

        if rlen != 0 {
            let aligned = 0x4000_0000u32 & mask;
            if u64::from(aligned) + u64::from(rlen) <= 0x1_0000_0000 {
                let res = root.set_bounds(aligned, rlen);
                assert!(
                    res.exact,
                    "crrl/cram not exact for len={len:#x} mask={mask:#x} rlen={rlen:#x}"
                );
                let b = res.capability.bounds();
                assert_eq!(b.base, u64::from(aligned));
                assert_eq!(b.top, u64::from(aligned) + u64::from(rlen));
            }
        }

        for &base in &bases {
            let res = root.set_bounds(base, len);
            let (ref_exact, ref_e, ref_b, ref_t) = sail_cheriot_set_bounds(base, len);
            assert_eq!(
                res.exact, ref_exact,
                "exact mismatch base={base:#x} len={len:#x}"
            );
            assert_eq!(res.capability.exponent, ref_e);
            assert_eq!(res.capability.base_mantissa, ref_b);
            assert_eq!(res.capability.top_mantissa, ref_t);
            assert!(
                res.capability.exponent <= 14 || res.capability.exponent == 24,
                "exponent landed in band gap: {}",
                res.capability.exponent
            );

            let rd = root.set_bounds_round_down(base, len);
            let (rd_e, rd_b, rd_t) = sail_cheriot_set_bounds_round_down(base, len);
            assert_eq!(rd.exponent, rd_e);
            assert_eq!(rd.base_mantissa, rd_b);
            assert_eq!(rd.top_mantissa, rd_t);
            assert!(rd.exponent <= 14);
            if u64::from(base) + u64::from(len) <= 0x1_0000_0000 {
                let b = rd.bounds();
                assert_eq!(b.base, u64::from(base));
                assert!(b.top <= u64::from(base) + u64::from(len));
                if len == 0 {
                    assert_eq!(rd.length(), 0);
                } else {
                    assert!(rd.length() > 0 && rd.length() <= u64::from(len));
                }
            }
        }
    }
}

#[test]
fn cheriot_exhaustive_sealing_and_and_perms() {
    let exe_cap = Cheriot::executable_root();
    let mem_cap = Cheriot::memory_root();
    let seal_root = Cheriot::sealing_root();

    for otype in 0u32..=16 {
        let auth = seal_root.set_address_checked(otype);
        assert!(auth.tag);

        for cap in [exe_cap, mem_cap] {
            let sealed = sail_cheriot_seal(cap, auth);
            let expect_valid = if cap.execute {
                otype >= 1 && otype <= 7
            } else {
                otype >= 9 && otype <= 15
            };
            assert_eq!(
                sealed.tag, expect_valid,
                "seal validity mismatch exe={} otype={otype}",
                cap.execute
            );
            if expect_valid {
                assert!(sealed.is_sealed());
                assert_eq!(sealed.object_type, otype);
                let resealed = sail_cheriot_seal(sealed, auth);
                assert!(!resealed.tag);
                let unsealed = sail_cheriot_unseal(sealed, auth);
                assert!(unsealed.tag);
                assert!(!unsealed.is_sealed());
                assert_eq!(unsealed.object_type, 0);
                let local_auth = sail_cheriot_and_perms(auth, !1u32);
                assert!(local_auth.tag && !local_auth.global);
                let local_unsealed = sail_cheriot_unseal(sealed, local_auth);
                assert!(local_unsealed.tag && !local_unsealed.global);
                let narrow_addr = if otype == 15 { 1 } else { otype + 1 };
                let narrow_auth = seal_root
                    .set_address_checked(narrow_addr)
                    .set_bounds(narrow_addr, 1)
                    .capability;
                let bad_unseal = sail_cheriot_unseal(sealed, narrow_auth);
                assert!(!bad_unseal.tag);
            }
        }
    }

    let masks: [u32; 10] = [
        0x000, 0x001, 0xffe, 0xfff, 0x0ff, 0xf00, 0x03f, 0x555, 0xaaa, 0x1ff,
    ];
    for cperms in 0u64..64 {
        for cotype in [0u64, 1, 5] {
            let bits = (cperms << 57) | (cotype << 54) | (0xfu64 << 50) | (0x100u64 << 41);
            let cap = Cheriot::decode(true, bits);
            let old_perms = cap.permissions();
            for &mask in &masks {
                let res = sail_cheriot_and_perms(cap, mask);
                let new_perms = res.permissions();
                assert_eq!(
                    new_perms & !old_perms,
                    0,
                    "permission gain cperms={cperms:#x} mask={mask:#x}"
                );
                assert_eq!(new_perms & !(old_perms & mask), 0);
                if cap.is_sealed() && (mask | 1) != 0xfff {
                    assert!(!res.tag);
                } else {
                    assert!(res.tag);
                }
            }
        }
    }
}

#[test]
fn cheriot_regression_set_address_checked_clears_tag_when_sealed() {
    let sealed_exe = Cheriot::executable_root().sealed_as(1);
    assert!(sealed_exe.tag && sealed_exe.is_sealed());
    let moved = sealed_exe.set_address_checked(0x1000);
    assert!(
        !moved.tag,
        "set_address_checked must clear tag on a sealed CHERIoT capability"
    );
    let same = sealed_exe.set_address_checked(sealed_exe.address);
    assert!(
        !same.tag,
        "set_address_checked must clear tag on a sealed CHERIoT capability even for same address"
    );
}

#[test]
fn y_exhaustive_permissions_and_malformed_bounds() {
    let mut valid_count = 0usize;
    for bits in 0u64..512 {
        let spec_valid = sail_y_perms_valid(bits);
        let decoded = YPerms::decode(bits);
        assert_eq!(
            decoded.is_some(),
            spec_valid,
            "permission validity mismatch bits={bits:#05x}"
        );
        if let Some(d) = decoded {
            valid_count += 1;
            assert_eq!(d.permissions.encode(d.mode), bits);
            let leg = d.permissions.legalized(d.mode);
            assert!(leg.permissions == d.permissions);
            assert!(leg.mode == d.mode);
        }

        let raw = YPerms {
            access_system_registers: (bits & (1 << 5)) != 0,
            capability: (bits & (1 << 1)) != 0,
            execute: (bits & (1 << 4)) != 0,
            load_global: (bits & (1 << 7)) != 0,
            load_mutable: (bits & (1 << 6)) != 0,
            read: (bits & (1 << 3)) != 0,
            store_local: (bits & (1 << 8)) != 0,
            write: (bits & (1 << 2)) != 0,
        };
        let mode = if (bits & 1) != 0 {
            PointerMode::Integer
        } else {
            PointerMode::Capability
        };
        let legal = raw.legalized(mode);
        let encoded = legal.permissions.encode(legal.mode);
        assert!(YPerms::decode(encoded).is_some());
        assert_eq!(
            encoded & !bits,
            0,
            "legalized gained permission bit: raw={bits:#x} legal={encoded:#x}"
        );

        for level in 0u64..2 {
            for sw in [0u64, 5, 0xf] {
                let packed = legal.permissions.pack(level, sw);
                let unpacked = YPerms::unpack(packed);
                assert!(unpacked.permissions == legal.permissions);
                assert_eq!(unpacked.level, level);
                assert_eq!(unpacked.software, sw);
            }
        }
    }
    assert_eq!(
        valid_count, 90,
        "RV64Y must have exactly 90 valid (AP, P) combinations"
    );

    let valid_perms_meta = 0x1ffu64 << 44;
    for enc_e in 0u64..64 {
        let te = (enc_e >> 3) & 7;
        let be = enc_e & 7;
        for b_hi in [0u64, 1, 0x3ff, 0x400, 0x7ff] {
            for t_hi in [0u64, 1, 0x100, 0x1ff] {
                let meta = valid_perms_meta | (t_hi << 17) | (te << 14) | (b_hi << 3) | be;
                let cap = Y::from_parts(true, meta, 0x1234_5678_9abc_def0);
                assert_eq!(cap.is_malformed(), sail_y_is_malformed(meta));
                let ref_b = sail_y_bounds(meta, cap.address);
                match (cap.bounds(), ref_b) {
                    (Some(got), Some((rb, rt))) => {
                        assert_eq!((got.base, got.top), (rb, rt));
                        assert!(got.top >= u128::from(got.base));
                        assert_eq!(cap.length(), got.top - u128::from(got.base));
                    }
                    (None, None) => {
                        assert_eq!(cap.base(), 0);
                        assert_eq!(cap.top(), 0);
                        assert_eq!(cap.length(), 0);
                    }
                    _ => panic!("malformed disagreement meta={meta:#018x}"),
                }
            }
        }
    }

    for bit in (28u32..=42).chain(53u32..=59) {
        let mut cap = Y::root();
        cap.metadata |= 1u64 << bit;
        assert!(!cap.reserved_valid());
        assert!(cap.is_malformed());
        assert!(cap.bounds().is_none());
        let moved = cap.set_address_checked(0, true);
        assert!(!moved.tag);
    }
}

#[test]
fn y_exhaustive_exponents_0_to_52() {
    let root = Y::root();
    for e in 0u32..=52 {
        let len_exact: u64 = if e == 0 {
            0x0fff
        } else if e == 52 {
            1u64 << 63
        } else {
            let shift = e + 3;
            0x201u64 << shift
        };
        let align_mask = Y::representable_mask(len_exact);
        let repr_len = Y::representable_length(len_exact);
        assert_eq!(align_mask, sail_y_repr_mask(len_exact), "yamask e={e}");
        assert_eq!(repr_len, sail_y_repr_len(len_exact), "y repr_len e={e}");

        let base = if repr_len == 0 {
            0
        } else {
            (0x2000_0000_0000_0000u64 & align_mask).min(u64::MAX - repr_len + 1) & align_mask
        };
        let top = if repr_len == 0 {
            1u128 << 64
        } else {
            u128::from(base) + u128::from(repr_len)
        };
        let changed = root.set_bounds(base, top);
        let (ref_exact, ref_ebt) = sail_y_set_bounds(base, top);
        assert_eq!(
            changed.exact, ref_exact,
            "e={e} base={base:#x} top={top:#x}"
        );
        assert_eq!(changed.capability.metadata & ((1 << 27) - 1), ref_ebt);
        assert!(changed.exact, "aligned repr_len must be exact at e={e}");
        let bounds = changed.capability.bounds().expect("well-formed");
        assert_eq!(bounds.base, base);
        assert_eq!(bounds.top, top);

        let mid = base.wrapping_add((repr_len / 2).max(1) - 1);
        for &probe in &[base, mid, (top - 1) as u64] {
            let moved = changed.capability.set_address_checked(probe, false);
            assert!(moved.tag, "in-bounds addr {probe:#x} lost tag at e={e}");
            assert!(moved.bounds() == Some(bounds));
        }

        if e >= 1 && base < u64::MAX - 4 && top + 3 <= (1u128 << 64) {
            let inexact_base = base + 1;
            let inexact_top = top + 1;
            let inx = root.set_bounds(inexact_base, inexact_top);
            let (rx, rebt) = sail_y_set_bounds(inexact_base, inexact_top);
            assert_eq!(inx.exact, rx);
            assert_eq!(inx.capability.metadata & ((1 << 27) - 1), rebt);
            assert!(!inx.exact, "expected inexact at e={e}");
            let b2 = inx.capability.bounds().expect("well-formed");
            assert!(b2.base <= inexact_base && b2.top >= inexact_top);
        }
    }

    let sealed = root.set_bounds(0x1000, 0x2000).capability.sealed();
    assert!(sealed.tag && sealed.is_sealed());
    assert!(!sealed.set_address_checked(0x1000, false).tag);
    assert!(sealed.set_address_checked(0x1000, true).tag);
    assert!(!sealed.set_address_checked(0x1004, true).tag);
    assert!(!sealed.set_address_checked(0x1004, false).tag);
    assert!(!sealed.increment_address(0).tag);
    assert!(!sealed.increment_address(4).tag);
}

fn run_cheriot_fuzz(iterations: usize, seed: u64) {
    let mut rng = Rng::new(seed);
    let roots = [
        Cheriot::memory_root(),
        Cheriot::executable_root(),
        Cheriot::sealing_root(),
    ];

    for iter in 0..iterations {
        let raw_bits = rng.next_u64();
        let raw_tag = rng.next_bool();
        let decoded = Cheriot::decode(raw_tag, raw_bits);
        assert_eq!(
            decoded.encode(),
            raw_bits,
            "cheriot iter {iter}: encode(decode({raw_bits:#018x})) mismatch"
        );
        let got_b = decoded.bounds();
        let (ref_base, ref_top) = sail_cheriot_bounds(
            decoded.address,
            decoded.exponent,
            decoded.base_mantissa,
            decoded.top_mantissa,
        );
        assert_eq!(
            (got_b.base, got_b.top),
            (ref_base, ref_top),
            "cheriot iter {iter}: bounds mismatch raw={raw_bits:#018x}"
        );
        assert_eq!(
            decoded.length(),
            ref_top.wrapping_sub(ref_base) & 0x1_ffff_ffff
        );

        let root = roots[(rng.next_u64() as usize) % roots.len()];
        let p_base = rng.biased_u32();
        let p_len = rng.biased_u32();
        let p_in = root.in_bounds(p_base, u64::from(p_len));
        let p_res = root.set_bounds(p_base, p_len);
        let (ref_exact, ref_e, ref_b, ref_t) = sail_cheriot_set_bounds(p_base, p_len);
        assert_eq!(
            (
                p_res.exact,
                p_res.capability.exponent,
                p_res.capability.base_mantissa,
                p_res.capability.top_mantissa
            ),
            (ref_exact, ref_e, ref_b, ref_t),
            "cheriot iter {iter}: set_bounds mismatch base={p_base:#x} len={p_len:#x}"
        );
        let parent = p_res.capability.cleared_if(!p_in);

        if parent.tag {
            let pb = parent.bounds();
            assert!(pb.base <= u64::from(p_base));
            assert!(pb.top >= u64::from(p_base) + u64::from(p_len));
            assert_eq!(
                p_res.exact,
                pb.base == u64::from(p_base) && pb.top == u64::from(p_base) + u64::from(p_len),
                "cheriot iter {iter}: exact flag mismatch base={p_base:#x} len={p_len:#x}"
            );

            let c_addr = if pb.top > pb.base {
                let span = (pb.top - pb.base) as u32;
                let off = if span == 0 {
                    rng.biased_u32()
                } else {
                    rng.next_u32() % span
                };
                (pb.base as u32).wrapping_add(off)
            } else {
                pb.base as u32
            };
            let moved = parent.set_address_checked(c_addr);
            assert!(
                moved.tag && moved.bounds() == pb,
                "cheriot iter {iter}: in-bounds address {c_addr:#x} not representable in [{:#x}, {:#x})",
                pb.base,
                pb.top
            );

            let c_len = rng.biased_u32();
            let c_in = moved.in_bounds(moved.address, u64::from(c_len));
            let c_res = moved.set_bounds(moved.address, c_len);
            let child_round = c_res.capability.cleared_if(!c_in);
            let child_exact = c_res.capability.cleared_if(!(c_in && c_res.exact));

            if child_round.tag {
                let cb = child_round.bounds();
                assert!(
                    cb.base >= pb.base && cb.top <= pb.top,
                    "cheriot iter {iter}: monotonicity violated parent=[{:#x},{:#x}) child=[{:#x},{:#x})",
                    pb.base,
                    pb.top,
                    cb.base,
                    cb.top
                );
            }
            if child_exact.tag {
                let cb = child_exact.bounds();
                assert_eq!(cb.base, u64::from(moved.address));
                assert_eq!(cb.top, u64::from(moved.address) + u64::from(c_len));
                assert!(cb.base >= pb.base && cb.top <= pb.top);
            }

            let rd = moved.set_bounds_round_down(moved.address, c_len);
            let (rd_e, rd_b, rd_t) = sail_cheriot_set_bounds_round_down(moved.address, c_len);
            assert_eq!(
                (rd.exponent, rd.base_mantissa, rd.top_mantissa),
                (rd_e, rd_b, rd_t)
            );
            let rd_checked = rd.cleared_if(!c_in);
            if rd_checked.tag {
                let rb = rd_checked.bounds();
                assert_eq!(rb.base, u64::from(moved.address));
                assert!(rb.top <= u64::from(moved.address) + u64::from(c_len));
                assert!(rb.base >= pb.base && rb.top <= pb.top);
            }
        }

        let r_len_in = rng.biased_u32();
        let mask = Cheriot::representable_mask(r_len_in);
        let rlen = Cheriot::representable_length(r_len_in);
        assert_eq!(mask, sail_cheriot_repr_mask(r_len_in));
        assert_eq!(rlen, sail_cheriot_repr_len(r_len_in));
        if rlen != 0 {
            let b_aligned = rng.next_u32() & mask;
            if u64::from(b_aligned) + u64::from(rlen) <= 0x1_0000_0000 {
                let chk = Cheriot::memory_root().set_bounds(b_aligned, rlen);
                assert!(
                    chk.exact,
                    "cheriot iter {iter}: crrl/cram not exact len={r_len_in:#x} base={b_aligned:#x} rlen={rlen:#x}"
                );
            }
        }

        let new_addr = rng.biased_u32();
        let delta = new_addr.wrapping_sub(decoded.address);
        let sa = decoded.set_address(new_addr);
        let ia = decoded.increment_address(delta);
        assert!(sa == ia);
        assert_eq!(sa.exact, decoded.bounds_equal(&sa.capability));
        let checked = decoded.set_address_checked(new_addr);
        let expected_tag = decoded.tag && sa.exact && !decoded.is_sealed();
        assert_eq!(
            checked.tag,
            expected_tag,
            "cheriot iter {iter}: set_address_checked tag mismatch sealed={} exact={}",
            decoded.is_sealed(),
            sa.exact
        );

        let perm_mask = rng.next_u32() & 0xfff;
        let attenuated = sail_cheriot_and_perms(decoded, perm_mask);
        assert_eq!(attenuated.permissions() & !decoded.permissions(), 0);
        assert_eq!(
            attenuated.tag,
            decoded.tag && !(decoded.is_sealed() && (perm_mask | 1) != 0xfff)
        );
    }
}

fn run_y_fuzz(iterations: usize, seed: u64) {
    let mut rng = Rng::new(seed);
    let root = Y::root();

    for iter in 0..iterations {
        let mut raw_meta = rng.next_u64();
        if rng.next_bool() {
            raw_meta &= !((0x7fu64 << 53) | (0x7fffu64 << 28));
            let perm_bits = (raw_meta >> 44) & 0x1ff;
            let raw_p = YPerms {
                access_system_registers: (perm_bits & (1 << 5)) != 0,
                capability: (perm_bits & (1 << 1)) != 0,
                execute: (perm_bits & (1 << 4)) != 0,
                load_global: (perm_bits & (1 << 7)) != 0,
                load_mutable: (perm_bits & (1 << 6)) != 0,
                read: (perm_bits & (1 << 3)) != 0,
                store_local: (perm_bits & (1 << 8)) != 0,
                write: (perm_bits & (1 << 2)) != 0,
            };
            let raw_m = if (perm_bits & 1) != 0 {
                PointerMode::Integer
            } else {
                PointerMode::Capability
            };
            let leg = raw_p.legalized(raw_m);
            raw_meta = (raw_meta & !(0x1ffu64 << 44)) | (leg.permissions.encode(leg.mode) << 44);
        }
        let raw_addr = rng.biased_u64();
        let raw_tag = rng.next_bool();
        let raw_cap = Y::from_parts(raw_tag, raw_meta, raw_addr);

        let ref_malformed = sail_y_is_malformed(raw_meta);
        assert_eq!(
            raw_cap.is_malformed(),
            ref_malformed,
            "y iter {iter}: is_malformed mismatch meta={raw_meta:#018x}"
        );
        let ref_bounds = sail_y_bounds(raw_meta, raw_addr);
        match (raw_cap.bounds(), ref_bounds) {
            (Some(b), Some((rb, rt))) => {
                assert_eq!(
                    (b.base, b.top),
                    (rb, rt),
                    "y iter {iter}: bounds mismatch meta={raw_meta:#018x} addr={raw_addr:#018x}"
                );
                assert!(
                    b.top >= u128::from(b.base),
                    "y iter {iter}: top < base for non-malformed meta={raw_meta:#018x}"
                );
                assert_eq!(raw_cap.length(), b.top - u128::from(b.base));
            }
            (None, None) => {
                assert_eq!(raw_cap.base(), 0);
                assert_eq!(raw_cap.top(), 0);
                assert_eq!(raw_cap.length(), 0);
            }
            _ => panic!("y iter {iter}: bounds None/Some mismatch meta={raw_meta:#018x}"),
        }

        let p_base = rng.biased_u64();
        let p_len = rng.biased_u64();
        let p_top = u128::from(p_base) + u128::from(p_len);
        let p_in = root.in_bounds_unwrapped(p_base, p_len);
        let p_res = root.set_bounds(p_base, p_top);
        let (ref_exact, ref_ebt) = sail_y_set_bounds(p_base, p_top);
        assert_eq!(
            p_res.exact, ref_exact,
            "y iter {iter}: set_bounds exact mismatch base={p_base:#x} len={p_len:#x}"
        );
        assert_eq!(
            p_res.capability.metadata & ((1u64 << 27) - 1),
            ref_ebt,
            "y iter {iter}: set_bounds ebt mismatch base={p_base:#x} len={p_len:#x}"
        );

        let parent = p_res
            .capability
            .cleared_if(!p_in || p_res.capability.is_malformed());

        if parent.tag {
            let pb = parent.bounds().expect("tagged parent must be well-formed");
            assert!(pb.base <= p_base && pb.top >= p_top);
            assert_eq!(p_res.exact, pb.base == p_base && pb.top == p_top);
            assert!(parent.is_subset_of(&root));

            let c_addr = if pb.top > u128::from(pb.base) {
                let span = pb.top - u128::from(pb.base);
                let off = if span >= (1u128 << 64) {
                    rng.biased_u64()
                } else {
                    rng.next_u64() % (span as u64)
                };
                pb.base.wrapping_add(off)
            } else {
                pb.base
            };
            let moved = parent.set_address_checked(c_addr, false);
            assert!(
                moved.tag && moved.bounds() == Some(pb),
                "y iter {iter}: in-bounds addr {c_addr:#x} lost tag in [{:#x}, {:#x})",
                pb.base,
                pb.top
            );

            let c_len = rng.biased_u64();
            let c_top = u128::from(moved.address) + u128::from(c_len);
            let c_in = moved.in_bounds_unwrapped(moved.address, c_len);
            let c_res = moved.set_bounds(moved.address, c_top);
            let child_round = c_res
                .capability
                .cleared_if(!c_in || c_res.capability.is_malformed() || moved.is_sealed());
            let child_exact = c_res.capability.cleared_if(
                !c_in || !c_res.exact || c_res.capability.is_malformed() || moved.is_sealed(),
            );

            if child_round.tag {
                let cb = child_round.bounds().expect("well-formed child");
                assert!(
                    cb.base >= pb.base && cb.top <= pb.top,
                    "y iter {iter}: monotonicity violated parent=[{:#x},{:#x}) child=[{:#x},{:#x})",
                    pb.base,
                    pb.top,
                    cb.base,
                    cb.top
                );
                assert!(child_round.is_subset_of(&parent));
            }
            if child_exact.tag {
                let cb = child_exact.bounds().expect("well-formed exact child");
                assert_eq!(cb.base, moved.address);
                assert_eq!(cb.top, c_top);
                assert!(cb.base >= pb.base && cb.top <= pb.top);
                assert!(child_exact.is_subset_of(&parent));
            }
        }

        let r_len_in = rng.biased_u64();
        let mask = Y::representable_mask(r_len_in);
        let rlen = Y::representable_length(r_len_in);
        assert_eq!(mask, sail_y_repr_mask(r_len_in));
        assert_eq!(rlen, sail_y_repr_len(r_len_in));
        if rlen != 0 {
            let b_aligned = rng.next_u64() & mask;
            let t_aligned = u128::from(b_aligned) + u128::from(rlen);
            if t_aligned <= (1u128 << 64) {
                let chk = root.set_bounds(b_aligned, t_aligned);
                assert!(
                    chk.exact,
                    "y iter {iter}: yamask/repr_len not exact len={r_len_in:#x} base={b_aligned:#x} rlen={rlen:#x}"
                );
            }
        }

        let new_addr = rng.biased_u64();
        let allow_same = rng.next_bool();
        let sa = raw_cap.set_address(new_addr);
        let expected_exact = match (raw_cap.bounds(), sa.capability.bounds()) {
            (Some(a), Some(b)) => a == b,
            _ => false,
        };
        assert_eq!(sa.exact, expected_exact);
        let checked = raw_cap.set_address_checked(new_addr, allow_same);
        let sealed_blocks = raw_cap.is_sealed() && (!allow_same || new_addr != raw_cap.address);
        let expected_tag = raw_cap.tag && sa.exact && !sealed_blocks && !raw_cap.is_malformed();
        assert_eq!(
            checked.tag, expected_tag,
            "y iter {iter}: set_address_checked tag mismatch"
        );
        let delta = new_addr.wrapping_sub(raw_cap.address);
        let inc = raw_cap.increment_address(delta);
        assert!(inc == raw_cap.set_address_checked(new_addr, false));

        if !raw_cap.is_malformed() {
            let clear_mask = rng.next_u64();
            let old_packed = raw_cap.packed_permissions();
            let unpacked = YPerms::unpack(old_packed & !clear_mask);
            let updated = raw_cap
                .with_permissions(unpacked.permissions)
                .with_level(unpacked.level)
                .with_software_permissions(unpacked.software);
            assert!(!updated.is_malformed());
            let new_packed = updated.packed_permissions();
            assert_eq!(
                new_packed & !old_packed,
                0,
                "y iter {iter}: clear_perms gained bit old={old_packed:#x} new={new_packed:#x}"
            );
            assert!(updated.is_subset_of(&raw_cap));
        }
    }
}

#[test]
fn fuzz_cheriot_250k() {
    run_cheriot_fuzz(250_000, 0x4348_4552_496f_5401);
}

#[test]
fn fuzz_y_250k() {
    run_y_fuzz(250_000, 0x5256_3634_5900_0001);
}

#[test]
#[ignore]
fn fuzz_cheriot_1m() {
    run_cheriot_fuzz(1_000_000, 0x4348_4552_496f_54ff);
}

#[test]
#[ignore]
fn fuzz_y_1m() {
    run_y_fuzz(1_000_000, 0x5256_3634_5900_00ff);
}
