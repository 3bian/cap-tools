// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_elf::eh_frame::{
    CFA_DEF_CFA, CFA_DEF_CFA_OFFSET, CFA_OFFSET, HdrEntry, PE_DATAREL_SDATA4, PE_PCREL_SDATA4,
    PE_UDATA4, encode_advance, encode_def_cfa, encode_def_cfa_offset, encode_offset, scan_fdes,
    write_cie, write_eh_frame_hdr,
};
use cap_common_elf::field::Field;

#[test]
fn cie_encoding_plain_and_personality() {
    let mut buf = [0u8; 64];
    let mut pers = None;
    let n = write_cie(64, false, false, &mut pers, &mut buf);
    assert!(n >= 16 && n.is_multiple_of(8), "aligned CIE size: {n}");
    assert_eq!(pers, None);
    assert_eq!(Field::get32(&buf, 0) as usize, n - 4);
    assert_eq!(Field::get32(&buf, 4), 0);
    assert_eq!(buf[8], 1);
    assert_eq!(&buf[9..12], b"zR\0");

    let mut pers2 = None;
    let n2 = write_cie(64, true, true, &mut pers2, &mut buf);
    assert!(
        n2 >= 24 && n2.is_multiple_of(8),
        "aligned zPLR CIE size: {n2}"
    );
    let p_off = pers2.expect("personality offset recorded");
    assert!(p_off >= 16 && p_off + 4 <= n2);
    assert_eq!(&buf[9..14], b"zPLR\0");
}

#[test]
fn cfa_opcode_encoders() {
    let mut out = [0u8; 32];
    let n = encode_def_cfa(2, 16, &mut out);
    assert_eq!(&out[..n], &[CFA_DEF_CFA, 2, 16]);
    let n = encode_def_cfa_offset(32, &mut out);
    assert_eq!(&out[..n], &[CFA_DEF_CFA_OFFSET, 32]);
    let n = encode_offset(1, 2, &mut out);
    assert_eq!(&out[..n], &[CFA_OFFSET | 1, 2]);
    let n = encode_advance(12, &mut out);
    assert_eq!(&out[..n], &[0x40 | 12]);
}

#[test]
fn scan_fdes_and_eh_frame_hdr_sort() {
    let mut eh = [0u8; 96];
    let mut pers = None;
    let cie_len = write_cie(64, false, false, &mut pers, &mut eh);
    let eh_vaddr = 0x2000u64;
    let fde1_pos = cie_len;
    Field::put32(&mut eh, fde1_pos, 16);
    Field::put32(&mut eh, fde1_pos + 4, (fde1_pos + 4) as u32);
    let pc1_rel = (0x1200u64).wrapping_sub(eh_vaddr + fde1_pos as u64 + 8) as i32;
    Field::put32(&mut eh, fde1_pos + 8, pc1_rel as u32);
    Field::put32(&mut eh, fde1_pos + 12, 0x20);
    Field::put32(&mut eh, fde1_pos + 16, 0);

    let fde2_pos = fde1_pos + 20;
    Field::put32(&mut eh, fde2_pos, 16);
    Field::put32(&mut eh, fde2_pos + 4, (fde2_pos + 4) as u32);
    let pc2_rel = (0x1000u64).wrapping_sub(eh_vaddr + fde2_pos as u64 + 8) as i32;
    Field::put32(&mut eh, fde2_pos + 8, pc2_rel as u32);
    Field::put32(&mut eh, fde2_pos + 12, 0x10);
    Field::put32(&mut eh, fde2_pos + 16, 0);

    let mut entries = [HdrEntry {
        initial_loc: 0,
        fde_address: 0,
    }; 8];
    let count = scan_fdes(&eh[..fde2_pos + 20], eh_vaddr, &mut entries);
    assert_eq!(count, 2);
    assert_eq!(entries[0].initial_loc, 0x1000);
    assert_eq!(entries[0].fde_address, eh_vaddr + fde2_pos as u64);
    assert_eq!(entries[1].initial_loc, 0x1200);
    assert_eq!(entries[1].fde_address, eh_vaddr + fde1_pos as u64);

    let hdr_vaddr = 0x3000u64;
    let mut hdr = [0u8; 64];
    let hdr_len = write_eh_frame_hdr(hdr_vaddr, eh_vaddr, &entries[..count], &mut hdr);
    assert_eq!(hdr_len, 12 + 2 * 8);
    assert_eq!(hdr[0], 1);
    assert_eq!(hdr[1], PE_PCREL_SDATA4);
    assert_eq!(hdr[2], PE_UDATA4);
    assert_eq!(hdr[3], PE_DATAREL_SDATA4);
    assert_eq!(Field::get32(&hdr, 8), 2);
}
