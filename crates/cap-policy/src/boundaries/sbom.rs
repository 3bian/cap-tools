// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_kernel::check::read_token;
use cap_kernel::expr::{skip_sexpr, skip_ws};
use cap_kernel::inspect::sha256_hex;

use super::boundary_finding::BoundaryFinding;
use super::boundary_report::BoundaryReport;
use super::{
    CompGrant, MAX_CAPS_PER_GRANT, MAX_FILE_BYTES, MAX_GRANTS, ShortName, parse_cap_list,
    pos_at_offset, read_bytes,
};

#[allow(clippy::too_many_arguments)]
pub(super) fn audit_sbom_form(
    system: &mut System,
    fi: usize,
    sbom_path: &[u8],
    src: &[u8],
    fs: usize,
    fe: usize,
    grants: &[CompGrant; MAX_GRANTS],
    grant_count: usize,
    report: &mut BoundaryReport,
) {
    let mut p = fs + 1;
    let _ = read_token(src, &mut p);
    skip_ws(src, &mut p);
    if p >= fe || src[p] != b'{' {
        return;
    }
    let map_start = p + 1;
    let mut top_caps = [ShortName::empty(); MAX_CAPS_PER_GRANT];
    let mut top_cap_n = 0usize;
    let mut output_path: &[u8] = b"";
    let mut output_sha: &[u8] = b"";
    let mut packages_span = (0usize, 0usize);
    let mut comps_span = (0usize, 0usize);
    let mut units_span = (0usize, 0usize);

    let mut mp = map_start;
    while mp < fe {
        skip_ws(src, &mut mp);
        if mp >= fe || src[mp] == b'}' {
            break;
        }
        let k = match read_token(src, &mut mp) {
            Some(k) => k,
            None => break,
        };
        skip_ws(src, &mut mp);
        let vs = mp;
        if skip_sexpr(src, &mut mp).is_none() {
            break;
        }
        if k == b":caps" {
            top_cap_n = parse_cap_list(src, vs, mp, &mut top_caps);
            let mut ci = 0;
            while ci < top_cap_n {
                if is_overbroad_cap(top_caps[ci].slice()) {
                    let mut f = BoundaryFinding::empty();
                    f.code_idx = 9;
                    f.file_idx = fi;
                    f.pos = pos_at_offset(src, vs);
                    f.set_subject(b"sbom");
                    f.put_msg(b"SBOM declares forbidden ambient capability `");
                    f.put_msg(top_caps[ci].slice());
                    f.put_msg(b"`");
                    report.push(f);
                }
                ci += 1;
            }
        } else if k == b":output" {
            output_path = unquote(&src[vs..mp]);
        } else if k == b":sha256" {
            output_sha = unquote(&src[vs..mp]);
        } else if k == b":packages" {
            packages_span = (vs, mp);
        } else if k == b":compartments" {
            comps_span = (vs, mp);
        } else if k == b":units" {
            units_span = (vs, mp);
        }
    }

    if !output_path.is_empty()
        && !output_sha.is_empty()
        && verify_file_sha256(system, sbom_path, output_path, output_sha).is_err()
    {
        let mut f = BoundaryFinding::empty();
        f.code_idx = 11;
        f.file_idx = fi;
        f.pos = pos_at_offset(src, fs);
        f.set_subject(output_path);
        f.put_msg(b"SBOM output artifact `");
        f.put_msg(output_path);
        f.put_msg(b"` failed SHA-256 verification");
        report.push(f);
    }

    if packages_span.1 > packages_span.0 && src[packages_span.0] == b'[' {
        let mut vp = packages_span.0 + 1;
        while vp < packages_span.1 {
            skip_ws(src, &mut vp);
            if vp >= packages_span.1 || src[vp] == b']' {
                break;
            }
            let es = vp;
            if skip_sexpr(src, &mut vp).is_none() {
                break;
            }
            if src[es] != b'{' {
                continue;
            }
            let mut pkg_name: &[u8] = b"package";
            let mut pkg_path: &[u8] = b"";
            let mut pkg_sha: &[u8] = b"";
            let mut pkg_caps = [ShortName::empty(); MAX_CAPS_PER_GRANT];
            let mut pkg_cap_n = 0usize;
            let mut ep = es + 1;
            while ep < vp {
                skip_ws(src, &mut ep);
                if ep >= vp || src[ep] == b'}' {
                    break;
                }
                let k = match read_token(src, &mut ep) {
                    Some(k) => k,
                    None => break,
                };
                skip_ws(src, &mut ep);
                let vs = ep;
                if skip_sexpr(src, &mut ep).is_none() {
                    break;
                }
                if k == b":name" {
                    pkg_name = unquote(&src[vs..ep]);
                } else if k == b":path" {
                    pkg_path = unquote(&src[vs..ep]);
                } else if k == b":sha256" {
                    pkg_sha = unquote(&src[vs..ep]);
                } else if k == b":caps" {
                    pkg_cap_n = parse_cap_list(src, vs, ep, &mut pkg_caps);
                }
            }
            if !pkg_path.is_empty()
                && verify_file_sha256(system, sbom_path, pkg_path, pkg_sha).is_err()
            {
                let mut f = BoundaryFinding::empty();
                f.code_idx = 11;
                f.file_idx = fi;
                f.pos = pos_at_offset(src, es);
                f.set_subject(pkg_name);
                f.put_msg(b"SBOM package `");
                f.put_msg(pkg_name);
                f.put_msg(b"` failed SHA-256 pin verification");
                report.push(f);
            }
            check_sbom_caps(
                fi,
                src,
                es,
                pkg_name,
                &pkg_caps,
                pkg_cap_n,
                &top_caps,
                top_cap_n,
                grants,
                grant_count,
                report,
            );
        }
    }

    if comps_span.1 > comps_span.0 && src[comps_span.0] == b'[' {
        let mut vp = comps_span.0 + 1;
        while vp < comps_span.1 {
            skip_ws(src, &mut vp);
            if vp >= comps_span.1 || src[vp] == b']' {
                break;
            }
            let es = vp;
            if skip_sexpr(src, &mut vp).is_none() {
                break;
            }
            if src[es] != b'{' {
                continue;
            }
            let mut cname: &[u8] = b"compartment";
            let mut ccaps = [ShortName::empty(); MAX_CAPS_PER_GRANT];
            let mut ccap_n = 0usize;
            let mut ep = es + 1;
            while ep < vp {
                skip_ws(src, &mut ep);
                if ep >= vp || src[ep] == b'}' {
                    break;
                }
                let k = match read_token(src, &mut ep) {
                    Some(k) => k,
                    None => break,
                };
                skip_ws(src, &mut ep);
                let vs = ep;
                if skip_sexpr(src, &mut ep).is_none() {
                    break;
                }
                if k == b":name" {
                    cname = unquote(&src[vs..ep]);
                } else if k == b":caps" {
                    ccap_n = parse_cap_list(src, vs, ep, &mut ccaps);
                }
            }
            check_sbom_caps(
                fi,
                src,
                es,
                cname,
                &ccaps,
                ccap_n,
                &top_caps,
                top_cap_n,
                grants,
                grant_count,
                report,
            );
        }
    }

    if units_span.1 > units_span.0 && src[units_span.0] == b'[' {
        let mut vp = units_span.0 + 1;
        while vp < units_span.1 {
            skip_ws(src, &mut vp);
            if vp >= units_span.1 || src[vp] == b']' {
                break;
            }
            let es = vp;
            if skip_sexpr(src, &mut vp).is_none() {
                break;
            }
            if src[es] != b'{' {
                continue;
            }
            let mut obj_path: &[u8] = b"";
            let mut obj_sha: &[u8] = b"";
            let mut ep = es + 1;
            while ep < vp {
                skip_ws(src, &mut ep);
                if ep >= vp || src[ep] == b'}' {
                    break;
                }
                let k = match read_token(src, &mut ep) {
                    Some(k) => k,
                    None => break,
                };
                skip_ws(src, &mut ep);
                let vs = ep;
                if skip_sexpr(src, &mut ep).is_none() {
                    break;
                }
                if k == b":object" {
                    obj_path = unquote(&src[vs..ep]);
                } else if k == b":sha256" {
                    obj_sha = unquote(&src[vs..ep]);
                }
            }
            if !obj_path.is_empty()
                && !obj_sha.is_empty()
                && verify_file_sha256(system, sbom_path, obj_path, obj_sha).is_err()
            {
                let mut f = BoundaryFinding::empty();
                f.code_idx = 11;
                f.file_idx = fi;
                f.pos = pos_at_offset(src, es);
                f.set_subject(obj_path);
                f.put_msg(b"SBOM unit object `");
                f.put_msg(obj_path);
                f.put_msg(b"` failed SHA-256 verification");
                report.push(f);
            }
        }
    }
}

fn cap_in_list(list: &[ShortName], n: usize, cap: &[u8]) -> bool {
    let mut i = 0;
    while i < n {
        if list[i].slice() == cap {
            return true;
        }
        i += 1;
    }
    false
}

#[allow(clippy::too_many_arguments)]
fn check_sbom_caps(
    fi: usize,
    src: &[u8],
    offset: usize,
    subject: &[u8],
    caps: &[ShortName],
    cap_n: usize,
    top_caps: &[ShortName],
    top_cap_n: usize,
    grants: &[CompGrant; MAX_GRANTS],
    grant_count: usize,
    report: &mut BoundaryReport,
) {
    let explicit_grant = find_grant(grants, grant_count, subject);
    let mut i = 0;
    while i < cap_n {
        let cap = caps[i].slice();
        let overbroad = is_overbroad_cap(cap);
        let exceeds_top = top_cap_n > 0 && !cap_in_list(top_caps, top_cap_n, cap);
        let exceeds_grant = match explicit_grant {
            Some(gi) => !grants[gi].allows(cap),
            None => false,
        };
        if overbroad || exceeds_top || exceeds_grant {
            let mut f = BoundaryFinding::empty();
            f.code_idx = 9;
            f.file_idx = fi;
            f.pos = pos_at_offset(src, offset);
            f.set_subject(subject);
            f.put_msg(b"SBOM entry `");
            f.put_msg(subject);
            f.put_msg(b"` requests unauthorized or over-broad capability `");
            f.put_msg(cap);
            f.put_msg(b"`");
            report.push(f);
        }
        i += 1;
    }
}

fn eq_hex(a: &[u8], b: &[u8]) -> bool {
    a.eq_ignore_ascii_case(b)
}

fn find_grant(grants: &[CompGrant; MAX_GRANTS], grant_count: usize, name: &[u8]) -> Option<usize> {
    let mut i = 0;
    while i < grant_count {
        if grants[i].comp.slice() == name {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn is_overbroad_cap(cap: &[u8]) -> bool {
    cap == b":unrestricted"
        || cap == b"unrestricted"
        || cap == b":all"
        || cap == b"all"
        || cap == b":root"
        || cap == b"root"
        || cap == b":host-all"
        || cap == b"host-all"
        || cap == b":ambient"
        || cap == b"ambient"
}

fn unquote(tok: &[u8]) -> &[u8] {
    if tok.len() >= 2 && tok[0] == b'"' && tok[tok.len() - 1] == b'"' {
        &tok[1..tok.len() - 1]
    } else {
        tok
    }
}

fn verify_file_sha256(
    system: &mut System,
    sbom_path: &[u8],
    rel_or_abs: &[u8],
    expected_hex: &[u8],
) -> Result<(), bool> {
    if expected_hex.len() != 64 {
        return Err(false);
    }
    let mut fbuf = [0u8; MAX_FILE_BYTES];
    let mut flen = read_bytes(system, rel_or_abs, &mut fbuf);
    let mut opened = flen > 0 || system.size(rel_or_abs).is_ok();
    if !opened && !rel_or_abs.starts_with(b"/") {
        let mut dir_end = sbom_path.len();
        while dir_end > 0 && sbom_path[dir_end - 1] != b'/' {
            dir_end -= 1;
        }
        if dir_end > 0 && dir_end + rel_or_abs.len() <= 512 {
            let mut joined = [0u8; 512];
            joined[..dir_end].copy_from_slice(&sbom_path[..dir_end]);
            joined[dir_end..dir_end + rel_or_abs.len()].copy_from_slice(rel_or_abs);
            let jp = &joined[..dir_end + rel_or_abs.len()];
            if system.size(jp).is_ok() {
                flen = read_bytes(system, jp, &mut fbuf);
                opened = true;
            }
        }
    }
    if !opened {
        return Err(false);
    }
    let mut got = [0u8; 64];
    sha256_hex(&fbuf[..flen], &mut got);
    if eq_hex(&got, expected_hex) {
        Ok(())
    } else {
        Err(true)
    }
}
