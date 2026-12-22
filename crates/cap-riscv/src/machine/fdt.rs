// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::devices::DeviceModel;
use crate::devices::platform;
use crate::error::Error;
use crate::isa::Extension;
use crate::isa::Isa;
use crate::isa::Xlen;
use crate::machine::HARTS;
use crate::machine::bus::Bus;

pub const FDT_MAGIC: u32 = 0xd00d_feed;
pub const FDT_VERSION: u32 = 17;
pub const FDT_LAST_COMP_VERSION: u32 = 16;

pub const FDT_BEGIN_NODE: u32 = 1;
pub const FDT_END_NODE: u32 = 2;
pub const FDT_PROP: u32 = 3;
pub const FDT_END: u32 = 9;

const HEADER_SIZE: usize = 40;
const RSVMAP_SIZE: usize = 16;
const STRUCT_OFFSET: usize = HEADER_SIZE + RSVMAP_SIZE;
const MAX_STRUCT: usize = 24 * 1024;
const MAX_STRINGS: usize = 2048;
pub const MAX_DTB: usize = STRUCT_OFFSET + MAX_STRUCT + MAX_STRINGS;

const PLIC_PHANDLE: u32 = (HARTS as u32) + 16;
const TEST_PHANDLE: u32 = PLIC_PHANDLE + 1;
const UART_CLOCK_HZ: u32 = 1_843_200;
const PLIC_NDEV: u32 = 96;

pub struct FdtBlob {
    bytes: [u8; MAX_DTB],
    length: usize,
}

impl FdtBlob {
    pub const EMPTY: FdtBlob = FdtBlob {
        bytes: [0; MAX_DTB],
        length: 0,
    };

    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..self.length]
    }

    pub fn len(&self) -> usize {
        self.length
    }

    pub fn is_empty(&self) -> bool {
        self.length == 0
    }
}

struct FdtBuilder {
    structure: [u8; MAX_STRUCT],
    struct_len: usize,
    strings: [u8; MAX_STRINGS],
    strings_len: usize,
    overflowed: bool,
}

impl FdtBuilder {
    fn new() -> FdtBuilder {
        FdtBuilder {
            structure: [0; MAX_STRUCT],
            struct_len: 0,
            strings: [0; MAX_STRINGS],
            strings_len: 0,
            overflowed: false,
        }
    }

    fn put_u32(&mut self, value: u32) {
        if self.struct_len + 4 > MAX_STRUCT {
            self.overflowed = true;
            return;
        }
        let be = value.to_be_bytes();
        self.structure[self.struct_len] = be[0];
        self.structure[self.struct_len + 1] = be[1];
        self.structure[self.struct_len + 2] = be[2];
        self.structure[self.struct_len + 3] = be[3];
        self.struct_len += 4;
    }

    fn put_bytes(&mut self, data: &[u8]) {
        if self.struct_len + data.len() > MAX_STRUCT {
            self.overflowed = true;
            return;
        }
        let mut index = 0;
        while index < data.len() {
            self.structure[self.struct_len] = data[index];
            self.struct_len += 1;
            index += 1;
        }
    }

    fn align4(&mut self) {
        while !self.struct_len.is_multiple_of(4) {
            if self.struct_len >= MAX_STRUCT {
                self.overflowed = true;
                return;
            }
            self.structure[self.struct_len] = 0;
            self.struct_len += 1;
        }
    }

    fn intern_string(&mut self, name: &[u8]) -> u32 {
        let mut pos = 0;
        while pos < self.strings_len {
            let mut end = pos;
            while end < self.strings_len && self.strings[end] != 0 {
                end += 1;
            }
            if end - pos == name.len() && &self.strings[pos..end] == name {
                return pos as u32;
            }
            pos = end + 1;
        }
        let offset = self.strings_len;
        if offset + name.len() + 1 > MAX_STRINGS {
            self.overflowed = true;
            return 0;
        }
        let mut index = 0;
        while index < name.len() {
            self.strings[self.strings_len] = name[index];
            self.strings_len += 1;
            index += 1;
        }
        self.strings[self.strings_len] = 0;
        self.strings_len += 1;
        offset as u32
    }

    fn begin_node(&mut self, name: &[u8]) {
        self.put_u32(FDT_BEGIN_NODE);
        self.put_bytes(name);
        self.put_bytes(&[0]);
        self.align4();
    }

    fn end_node(&mut self) {
        self.put_u32(FDT_END_NODE);
    }

    fn prop_bytes(&mut self, name: &[u8], value: &[u8]) {
        let nameoff = self.intern_string(name);
        self.put_u32(FDT_PROP);
        self.put_u32(value.len() as u32);
        self.put_u32(nameoff);
        self.put_bytes(value);
        self.align4();
    }

    fn prop_empty(&mut self, name: &[u8]) {
        self.prop_bytes(name, &[]);
    }

    fn prop_u32(&mut self, name: &[u8], value: u32) {
        let be = value.to_be_bytes();
        self.prop_bytes(name, &be);
    }

    fn prop_u64(&mut self, name: &[u8], value: u64) {
        let be = value.to_be_bytes();
        self.prop_bytes(name, &be);
    }

    fn prop_reg(&mut self, base: u64, size: u64) {
        let mut buf = [0u8; 16];
        let b = base.to_be_bytes();
        let s = size.to_be_bytes();
        let mut i = 0;
        while i < 8 {
            buf[i] = b[i];
            buf[8 + i] = s[i];
            i += 1;
        }
        self.prop_bytes(b"reg", &buf);
    }

    fn prop_str(&mut self, name: &[u8], text: &[u8]) {
        let nameoff = self.intern_string(name);
        self.put_u32(FDT_PROP);
        self.put_u32((text.len() + 1) as u32);
        self.put_u32(nameoff);
        self.put_bytes(text);
        self.put_bytes(&[0]);
        self.align4();
    }

    fn prop_str_list(&mut self, name: &[u8], items: &[&[u8]]) {
        let nameoff = self.intern_string(name);
        let mut total = 0usize;
        let mut i = 0;
        while i < items.len() {
            total += items[i].len() + 1;
            i += 1;
        }
        self.put_u32(FDT_PROP);
        self.put_u32(total as u32);
        self.put_u32(nameoff);
        i = 0;
        while i < items.len() {
            self.put_bytes(items[i]);
            self.put_bytes(&[0]);
            i += 1;
        }
        self.align4();
    }

    fn prop_cells(&mut self, name: &[u8], cells: &[u32]) {
        let nameoff = self.intern_string(name);
        self.put_u32(FDT_PROP);
        self.put_u32((cells.len() * 4) as u32);
        self.put_u32(nameoff);
        let mut i = 0;
        while i < cells.len() {
            self.put_u32(cells[i]);
            i += 1;
        }
    }

    fn finish(&mut self, out: &mut FdtBlob) -> Result<(), Error> {
        self.put_u32(FDT_END);
        if self.overflowed {
            return Err(Error::internal(b"generated device tree overflowed buffer"));
        }
        let off_dt_struct = STRUCT_OFFSET as u32;
        let size_dt_struct = self.struct_len as u32;
        let off_dt_strings = off_dt_struct + size_dt_struct;
        let size_dt_strings = self.strings_len as u32;
        let totalsize = (off_dt_strings + size_dt_strings) as usize;
        if totalsize > MAX_DTB {
            return Err(Error::internal(
                b"generated device tree exceeds maximum size",
            ));
        }
        let header: [u32; 10] = [
            FDT_MAGIC,
            totalsize as u32,
            off_dt_struct,
            off_dt_strings,
            HEADER_SIZE as u32,
            FDT_VERSION,
            FDT_LAST_COMP_VERSION,
            0,
            size_dt_strings,
            size_dt_struct,
        ];
        let mut i = 0;
        while i < 10 {
            let be = header[i].to_be_bytes();
            let at = i * 4;
            out.bytes[at] = be[0];
            out.bytes[at + 1] = be[1];
            out.bytes[at + 2] = be[2];
            out.bytes[at + 3] = be[3];
            i += 1;
        }
        i = HEADER_SIZE;
        while i < STRUCT_OFFSET {
            out.bytes[i] = 0;
            i += 1;
        }
        i = 0;
        while i < self.struct_len {
            out.bytes[STRUCT_OFFSET + i] = self.structure[i];
            i += 1;
        }
        let str_base = STRUCT_OFFSET + self.struct_len;
        i = 0;
        while i < self.strings_len {
            out.bytes[str_base + i] = self.strings[i];
            i += 1;
        }
        out.length = totalsize;
        Ok(())
    }
}

fn format_hex_name(prefix: &[u8], value: u64, out: &mut [u8; 64]) -> usize {
    let mut len = 0;
    let mut i = 0;
    while i < prefix.len() && len < out.len() {
        out[len] = prefix[i];
        len += 1;
        i += 1;
    }
    if value == 0 {
        if len < out.len() {
            out[len] = b'0';
            len += 1;
        }
        return len;
    }
    let mut digits = [0u8; 16];
    let mut count = 0;
    let mut n = value;
    while n > 0 {
        let nibble = (n & 0xf) as usize;
        digits[count] = b"0123456789abcdef"[nibble];
        count += 1;
        n >>= 4;
    }
    while count > 0 && len < out.len() {
        count -= 1;
        out[len] = digits[count];
        len += 1;
    }
    len
}

fn build_isa_string(isa: &Isa, out: &mut [u8; 256]) -> usize {
    let mut len = 0;
    let prefix: &[u8] = match isa.xlen {
        Xlen::Rv32 => b"rv32",
        Xlen::Rv64 => b"rv64",
    };
    len = append_slice(out, len, prefix);
    if isa.has(Extension::E) {
        len = append_slice(out, len, b"e");
    } else {
        len = append_slice(out, len, b"i");
    }
    if isa.has(Extension::M) {
        len = append_slice(out, len, b"m");
    }
    if isa.has(Extension::A) {
        len = append_slice(out, len, b"a");
    }
    if isa.has(Extension::F) {
        len = append_slice(out, len, b"f");
    }
    if isa.has(Extension::D) {
        len = append_slice(out, len, b"d");
    }
    if isa.has(Extension::C) {
        len = append_slice(out, len, b"c");
    }
    if isa.has(Extension::V) {
        len = append_slice(out, len, b"v");
    }
    if isa.has(Extension::Y) {
        len = append_slice(out, len, b"y");
    }
    len = append_slice(out, len, b"_zicntr_zicsr_zifencei");
    if isa.has(Extension::Zba) {
        len = append_slice(out, len, b"_zba");
    }
    if isa.has(Extension::Zbb) {
        len = append_slice(out, len, b"_zbb");
    }
    if isa.has(Extension::Zbc) {
        len = append_slice(out, len, b"_zbc");
    }
    if isa.has(Extension::Zbs) {
        len = append_slice(out, len, b"_zbs");
    }
    if isa.has(Extension::Zicond) {
        len = append_slice(out, len, b"_zicond");
    }
    if isa.has(Extension::S) {
        len = append_slice(out, len, b"_sstc");
        if isa.xlen == Xlen::Rv64 {
            len = append_slice(out, len, b"_svade_svpbmt");
        }
    }
    len
}

fn append_slice(out: &mut [u8], pos: usize, src: &[u8]) -> usize {
    let mut at = pos;
    let mut i = 0;
    while i < src.len() && at < out.len() {
        out[at] = src[i];
        at += 1;
        i += 1;
    }
    at
}

fn collect_isa_extensions(isa: &Isa, out: &mut [&[u8]; 32]) -> usize {
    let mut n = 0;
    if isa.has(Extension::E) {
        out[n] = b"e";
        n += 1;
    } else {
        out[n] = b"i";
        n += 1;
    }
    if isa.has(Extension::M) {
        out[n] = b"m";
        n += 1;
    }
    if isa.has(Extension::A) {
        out[n] = b"a";
        n += 1;
    }
    if isa.has(Extension::F) {
        out[n] = b"f";
        n += 1;
    }
    if isa.has(Extension::D) {
        out[n] = b"d";
        n += 1;
    }
    if isa.has(Extension::C) {
        out[n] = b"c";
        n += 1;
    }
    if isa.has(Extension::V) {
        out[n] = b"v";
        n += 1;
    }
    if isa.has(Extension::Y) {
        out[n] = b"y";
        n += 1;
    }
    out[n] = b"zicntr";
    n += 1;
    out[n] = b"zicsr";
    n += 1;
    out[n] = b"zifencei";
    n += 1;
    if isa.has(Extension::Zba) {
        out[n] = b"zba";
        n += 1;
    }
    if isa.has(Extension::Zbb) {
        out[n] = b"zbb";
        n += 1;
    }
    if isa.has(Extension::Zbc) {
        out[n] = b"zbc";
        n += 1;
    }
    if isa.has(Extension::Zbs) {
        out[n] = b"zbs";
        n += 1;
    }
    if isa.has(Extension::Zicond) {
        out[n] = b"zicond";
        n += 1;
    }
    if isa.has(Extension::Zfh) {
        out[n] = b"zfh";
        n += 1;
    }
    if isa.has(Extension::Zfhmin) {
        out[n] = b"zfhmin";
        n += 1;
    }
    if isa.has(Extension::Zfa) {
        out[n] = b"zfa";
        n += 1;
    }
    if isa.has(Extension::S) {
        out[n] = b"sstc";
        n += 1;
        if isa.xlen == Xlen::Rv64 {
            out[n] = b"svade";
            n += 1;
            out[n] = b"svpbmt";
            n += 1;
        }
    }
    n
}

#[derive(Clone, Copy)]
pub struct FdtConfig<'a> {
    pub isa: Isa,
    pub harts: usize,
    pub memory_base: u64,
    pub memory_size: u64,
    pub timebase: u64,
    pub uart_register_spacing: u64,
    pub cmdline: &'a [u8],
    pub initrd: Option<(u64, u64)>,
}

pub fn generate(config: &FdtConfig<'_>, bus: &Bus, out: &mut FdtBlob) -> Result<(), Error> {
    let mut fdt = FdtBuilder::new();
    let harts = config.harts.clamp(1, HARTS);

    fdt.begin_node(b"");
    fdt.prop_u32(b"#address-cells", 2);
    fdt.prop_u32(b"#size-cells", 2);
    fdt.prop_str(b"compatible", b"riscv-virtio");
    fdt.prop_str(b"model", b"riscv-virtio,cap-riscv");

    fdt.begin_node(b"chosen");
    fdt.prop_str(b"bootargs", config.cmdline);
    fdt.prop_str(b"stdout-path", b"/soc/serial@10000000");
    if let Some((start, end)) = config.initrd {
        fdt.prop_u64(b"linux,initrd-start", start);
        fdt.prop_u64(b"linux,initrd-end", end);
    }
    fdt.end_node();

    let mut mem_name = [0u8; 64];
    let mem_len = format_hex_name(b"memory@", config.memory_base, &mut mem_name);
    fdt.begin_node(&mem_name[..mem_len]);
    fdt.prop_str(b"device_type", b"memory");
    fdt.prop_reg(config.memory_base, config.memory_size);
    fdt.end_node();

    fdt.begin_node(b"cpus");
    fdt.prop_u32(b"#address-cells", 1);
    fdt.prop_u32(b"#size-cells", 0);
    fdt.prop_u32(b"timebase-frequency", config.timebase as u32);

    let mut isa_buf = [0u8; 256];
    let isa_len = build_isa_string(&config.isa, &mut isa_buf);
    let isa_base: &[u8] = match config.isa.xlen {
        Xlen::Rv32 => b"rv32i",
        Xlen::Rv64 => b"rv64i",
    };
    let mmu_type: &[u8] = match config.isa.xlen {
        Xlen::Rv32 => b"riscv,sv32",
        Xlen::Rv64 => b"riscv,sv48",
    };
    let mut ext_list: [&[u8]; 32] = [b""; 32];
    let ext_count = collect_isa_extensions(&config.isa, &mut ext_list);

    let mut hart = 0usize;
    while hart < harts {
        let mut cpu_name = [0u8; 64];
        let cpu_len = format_hex_name(b"cpu@", hart as u64, &mut cpu_name);
        fdt.begin_node(&cpu_name[..cpu_len]);
        fdt.prop_str(b"device_type", b"cpu");
        fdt.prop_str(b"compatible", b"riscv");
        fdt.prop_u32(b"reg", hart as u32);
        fdt.prop_str(b"status", b"okay");
        fdt.prop_str(b"riscv,isa", &isa_buf[..isa_len]);
        fdt.prop_str(b"riscv,isa-base", isa_base);
        fdt.prop_str_list(b"riscv,isa-extensions", &ext_list[..ext_count]);
        fdt.prop_str(b"mmu-type", mmu_type);

        fdt.begin_node(b"interrupt-controller");
        fdt.prop_u32(b"#interrupt-cells", 1);
        fdt.prop_empty(b"interrupt-controller");
        fdt.prop_str(b"compatible", b"riscv,cpu-intc");
        fdt.prop_u32(b"phandle", (hart as u32) + 1);
        fdt.end_node();

        fdt.end_node();
        hart += 1;
    }
    fdt.end_node();

    fdt.begin_node(b"soc");
    fdt.prop_u32(b"#address-cells", 2);
    fdt.prop_u32(b"#size-cells", 2);
    fdt.prop_str(b"compatible", b"simple-bus");
    fdt.prop_empty(b"ranges");

    fdt.begin_node(b"clint@2000000");
    fdt.prop_str_list(b"compatible", &[b"sifive,clint0", b"riscv,clint0"]);
    fdt.prop_reg(platform::CLINT, crate::devices::clint::Clint::SIZE);
    let mut clint_irqs = [0u32; HARTS * 4];
    let mut cidx = 0;
    hart = 0;
    while hart < harts {
        let ph = (hart as u32) + 1;
        clint_irqs[cidx] = ph;
        clint_irqs[cidx + 1] = 3;
        clint_irqs[cidx + 2] = ph;
        clint_irqs[cidx + 3] = 7;
        cidx += 4;
        hart += 1;
    }
    fdt.prop_cells(b"interrupts-extended", &clint_irqs[..cidx]);
    fdt.end_node();

    fdt.begin_node(b"plic@c000000");
    fdt.prop_u32(b"#address-cells", 0);
    fdt.prop_u32(b"#interrupt-cells", 1);
    fdt.prop_empty(b"interrupt-controller");
    fdt.prop_str_list(b"compatible", &[b"sifive,plic-1.0.0", b"riscv,plic0"]);
    fdt.prop_reg(platform::PLIC, crate::devices::plic::Plic::SIZE);
    fdt.prop_u32(b"riscv,ndev", PLIC_NDEV);
    fdt.prop_u32(b"phandle", PLIC_PHANDLE);
    let mut plic_irqs = [0u32; HARTS * 4];
    let mut pidx = 0;
    hart = 0;
    while hart < harts {
        let ph = (hart as u32) + 1;
        plic_irqs[pidx] = ph;
        plic_irqs[pidx + 1] = 11;
        plic_irqs[pidx + 2] = ph;
        plic_irqs[pidx + 3] = 9;
        pidx += 4;
        hart += 1;
    }
    fdt.prop_cells(b"interrupts-extended", &plic_irqs[..pidx]);
    fdt.end_node();

    fdt.begin_node(b"serial@10000000");
    fdt.prop_str(b"compatible", b"ns16550a");
    fdt.prop_reg(platform::UART, 0x100);
    fdt.prop_u32(b"clock-frequency", UART_CLOCK_HZ);
    let reg_shift = if config.uart_register_spacing == 4 {
        2u32
    } else {
        0u32
    };
    fdt.prop_u32(b"reg-shift", reg_shift);
    fdt.prop_u32(b"reg-io-width", 1);
    fdt.prop_u32(b"interrupt-parent", PLIC_PHANDLE);
    fdt.prop_u32(b"interrupts", platform::UART_INTERRUPT);
    fdt.end_node();

    fdt.begin_node(b"test@100000");
    fdt.prop_str_list(
        b"compatible",
        &[b"sifive,test1", b"sifive,test0", b"syscon"],
    );
    fdt.prop_reg(
        platform::TEST,
        crate::devices::test_device::TestDevice::SIZE,
    );
    fdt.prop_u32(b"phandle", TEST_PHANDLE);
    fdt.end_node();

    let mut dev = 0;
    while dev < bus.device_count() {
        let mapped = bus.device(dev);
        dev += 1;
        let is_virtio = match mapped.model {
            DeviceModel::VirtioBlock(_) | DeviceModel::VirtioNetwork(_) => true,
            _ => false,
        };
        if !is_virtio {
            continue;
        }
        let mut vname = [0u8; 64];
        let vlen = format_hex_name(b"virtio_mmio@", mapped.base, &mut vname);
        fdt.begin_node(&vname[..vlen]);
        fdt.prop_str(b"compatible", b"virtio,mmio");
        fdt.prop_reg(mapped.base, mapped.size);
        fdt.prop_u32(b"interrupt-parent", PLIC_PHANDLE);
        fdt.prop_u32(b"interrupts", mapped.interrupt);
        fdt.end_node();
    }

    fdt.end_node();
    fdt.end_node();

    fdt.finish(out)
}
