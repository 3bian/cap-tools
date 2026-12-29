# Compilation Analysis and Proof (CAP)

CAP is a capability-aware RISC-V (**RV32**, **RV64**, **CHERI RV64Y**, **CHERIoT**) compiler, safety verifier, firmware builder, and simulator toolchain written in Base Rust (a restricted, zero-`unsafe`, zero-dependency Rust subset).

```text
C / C++ / Rust / Asm -> CAP LISP (.lisp) -> cap-infer & cap-prove -> cap-lisp & cap-opt -> cap-as & cap-ld -> cap-riscv
                                                 (checked by cap-kernel & cap-policy)
```

## Build and Install

Requires **Rust 1.85+** (edition 2024).

```sh
mkdir -p ~/git
git clone https://github.com/3bian/cap-tools.git ~/git/cap-tools
cd ~/git/cap-tools
cargo build --workspace --release --jobs 2
mkdir -p ~/cap-tools
./target/release/cap install ~/cap-tools
```

`cap install` installs each binary once into `~/cap-tools` and creates relative symlinks for multi-call aliases (`cap-cc`, `cap-c++`, `cap-rustc`, `cap-lang-c++`, `cap-compat-*`). Verify the installation (or run the full workspace test suite):

```sh
~/cap-tools/cap --help
~/cap-tools/cap targets
cargo test --workspace
```

## Demos

Run from `~/git/cap-tools` after installing `~/cap-tools`. Upstream checkouts also live in `~/git`. In any interactive `cap-riscv` console, type `poweroff` or `exit` to shut down cleanly, or press `Ctrl-A X` (`Ctrl-A` then `x`) to quit `cap-riscv` immediately.

### 1. Live Memory Map (Browser)

Streams live heap allocations, frees, and hardware faults (RV32 PMP, CHERIoT, or RV64Y) to a browser grid. Start one simulator below, serve the page, and open `http://127.0.0.1:8000/memory-map.html`:

```sh
# Pick one target: RV32 PMP, CHERIoT, or CHERI RV64Y
~/cap-tools/cap-riscv --privileges mu \
  --device uart,at=0x10001000,io=websocket-listen:9104 \
  examples/cap-riscv/asm/memory-map/main.elf

~/cap-tools/cap-riscv --target rv32emc_xcheriot \
  --device uart,at=0x10001000,io=websocket-listen:9104 \
  examples/cap-riscv/asm/memory-map-cheriot/main.elf

~/cap-tools/cap-riscv --target rv64imacy_zicsr_zifencei \
  --device uart,at=0x10001000,io=websocket-listen:9104 \
  examples/cap-riscv/asm/memory-map-cheri/main.elf
```

```sh
python3 -m http.server 8000 --directory examples/cap-riscv/browser
```

### 2. CHERIoT RTOS and CHERIoT Rust

Builds and runs upstream CHERIoT RTOS and a mixed Base Rust + C++ firmware (`hello-rust`) on `cap-riscv` (more Rust examples live in `examples/cheriot-rtos/examples/`):

```sh
git clone --depth 1 --recurse-submodules --shallow-submodules \
  https://github.com/CHERIoT-Platform/cheriot-rtos.git ~/git/cheriot-rtos

~/cap-tools/cap make run --sdk ~/git/cheriot-rtos/sdk --jobs 2 \
  examples/cheriot-rtos/examples/hello-world/project.lisp

~/cap-tools/cap make run --sdk ~/git/cheriot-rtos/sdk --jobs 2 \
  examples/cheriot-rtos/examples/hello-rust/project.lisp
```

### 3. CHERIoT RTOS Network Stack (`01.SNTP`)

Builds and boots the upstream CHERIoT network stack with VirtIO-net and the userspace NAT bridge (`examples/cap-riscv/net-bridge.py`, no root/TAP needed; requires `~/git/cheriot-rtos` from Demo 2; pass `--local-sntp` to `net-bridge.py` for offline DNS/NTP):

```sh
git clone --depth 1 --recurse-submodules --shallow-submodules \
  https://github.com/CHERIoT-Platform/network-stack.git ~/git/network-stack

~/cap-tools/cap make run --sdk ~/git/cheriot-rtos/sdk --jobs 2 \
  examples/cheriot-network-stack/examples/01.SNTP/project.lisp
```

### 4. CHERI-Zephyr

Builds and runs CHERI-Zephyr samples, RV64Y purecap self-tests, and VirtIO-net DHCP/ping on `cap-riscv`:

```sh
git clone --depth 1 --branch collab-cheri-v0.5.0 \
  https://github.com/CHERI-Alliance/CHERI-zephyr.git ~/git/cheri-zephyr
patch -d ~/git/cheri-zephyr -p1 < examples/zephyr/rvy-0.9.10.patch

~/cap-tools/cap make run --sdk ~/git/cheri-zephyr --jobs 2 \
  examples/zephyr/samples/hello-world/project.lisp
~/cap-tools/cap make run --sdk ~/git/cheri-zephyr --jobs 2 \
  examples/zephyr/apps/cheri-selftest/project.lisp

~/cap-tools/cap make build --sdk ~/git/cheri-zephyr --build-dir /tmp/cap-zephyr-cheri-net --jobs 2 \
  examples/zephyr/apps/cheri-net/project.lisp
~/cap-tools/cap-riscv --target rv64imacy_zicsr_zifencei --privileges m --steps 40000000 \
  --device "ethernet,at=0x10001000,interrupt=2,io=program:python3 examples/cap-riscv/net-bridge.py" \
  /tmp/cap-zephyr-cheri-net/zephyr_cheri_net.elf
```

### 5. Purecap CheriBSD

Builds an RV64Y purecap CheriABI userspace binary and S-mode CheriBSD kernel against `CTSRD-CHERI/cheribsd`, then boots in `cap-riscv --sbi` with a CPIO rootfs and VirtIO-net networking (add `cap.selftest=1` to `--cmdline` to exit after the self-test instead of entering the interactive `cheribsd#` console):

```sh
git clone --depth 1 --branch cheri-rv64y-0910 \
  https://github.com/CTSRD-CHERI/cheribsd.git ~/git/cheribsd

~/cap-tools/cap make build --sdk ~/git/cheribsd --jobs 2 \
  examples/cheribsd/project.lisp
~/cap-tools/cap make build --sdk ~/git/cheribsd --build-dir /tmp/cap-cheribsd-build --jobs 2 \
  examples/cheribsd/kernel/project.lisp

(cd examples/cheribsd/rootfs && find . -print0 | sort -z | cpio --null -o -H newc --owner 0:0) \
  > /tmp/cap-cheribsd-rootfs.cpio

~/cap-tools/cap-riscv --sbi --target rv64imacy_zicsr_zifencei --memory 256MiB \
  --cmdline "earlycon=sbi console=ttyS0" \
  --initrd /tmp/cap-cheribsd-rootfs.cpio \
  --device "ethernet,at=0x10001000,interrupt=2,io=program:python3 examples/cap-riscv/net-bridge.py" \
  /tmp/cap-cheribsd-build/cheribsd_kernel.elf
```

### 6. Purecap CHERI-Linux 7.1 + BusyBox

Install the host packages needed for Kbuild generators and archive unpacking; all target compilation, assembly, and linking uses `cap-tools`.

```sh
sudo apt install build-essential bc bison flex cpio python3 bzip2 curl patch git
```

Builds purecap CHERI-Linux 7.1 (`CONFIG_CHERI_UABI_AND_KERNEL`), purecap RV64Y `musl 1.2.6`, and static purecap RV64Y `BusyBox 1.37.0` using `cap-tools`, then boots in `cap-riscv --sbi` with serial console, BusyBox `ash`, and VirtIO-net networking.

```sh
git clone --depth 1 --branch codasip-cheri-riscv-7.1 \
  https://github.com/CHERI-Alliance/linux.git ~/git/linux

curl -fsSL --retry 2 https://distfiles.alpinelinux.org/distfiles/v3.25/musl-1.2.6.tar.gz \
  | tar -xz -C ~/git
patch -d ~/git/musl-1.2.6 -p1 < examples/cheri-linux/musl-1.2.6.patch

curl -fsSL --retry 2 https://distfiles.alpinelinux.org/distfiles/v3.24/busybox-1.37.0.tar.bz2 \
  | tar -xj -C ~/git
patch -d ~/git/busybox-1.37.0 -p1 < examples/cheri-linux/busybox-1.37.0.patch

mkdir -p /tmp/cap-linux/headers /tmp/cap-linux/musl /tmp/cap-linux/busybox /tmp/cap-linux/build /tmp/cap-linux/sysroot/usr/include
make -C ~/git/linux O=/tmp/cap-linux/headers ARCH=riscv headers
cp -a /tmp/cap-linux/headers/usr/include/. /tmp/cap-linux/sysroot/usr/include/

(cd /tmp/cap-linux/musl && ~/git/musl-1.2.6/configure \
  --target=riscv64-linux-musl --prefix=/tmp/cap-linux/sysroot/usr \
  --disable-shared --disable-wrapper --with-malloc=oldmalloc \
  CROSS_COMPILE=~/cap-tools/cap-compat- \
  CFLAGS="--target=riscv64-unknown-linux-musl -march=rv64imafdcy_zicsr_zifencei -mabi=l64pc128d -mcmodel=medany --ignore-temporal --ignore-spatial")
make -C /tmp/cap-linux/musl -j2 install

make -C ~/git/busybox-1.37.0 O=/tmp/cap-linux/busybox allnoconfig
cat examples/cheri-linux/busybox.config >> /tmp/cap-linux/busybox/.config
make -C ~/git/busybox-1.37.0 O=/tmp/cap-linux/busybox olddefconfig
make -C /tmp/cap-linux/busybox -j2 ARCH=riscv CROSS_COMPILE=~/cap-tools/cap-compat- HOSTCC=gcc \
  CONFIG_PREFIX=/tmp/cap-linux/rootfs \
  CONFIG_EXTRA_CFLAGS="--sysroot=/tmp/cap-linux/sysroot --target=riscv64-unknown-linux-musl -march=rv64imafdcy_zicsr_zifencei -mabi=l64pc128d -mcmodel=medany --ignore-temporal --ignore-spatial -std=gnu11 -ffreestanding" \
  install
cp -a examples/cheri-linux/rootfs/. /tmp/cap-linux/rootfs/
(cd /tmp/cap-linux/rootfs && find . -print0 | sort -z | cpio --null -o -H newc --owner 0:0) > /tmp/cap-linux/initramfs.cpio

make -C ~/git/linux O=/tmp/cap-linux/build ARCH=riscv CROSS_COMPILE=~/cap-tools/cap-compat- tinyconfig
cat examples/cheri-linux/linux.config >> /tmp/cap-linux/build/.config
make -C ~/git/linux O=/tmp/cap-linux/build ARCH=riscv CROSS_COMPILE=~/cap-tools/cap-compat- olddefconfig
make -C ~/git/linux O=/tmp/cap-linux/build -j2 ARCH=riscv CROSS_COMPILE=~/cap-tools/cap-compat- \
  KCFLAGS="--ignore-temporal --ignore-spatial" Image

~/cap-tools/cap-riscv --sbi --target rv64imafdcy_zyhybrid_zicsr_zifencei --memory 256MiB \
  --cmdline "earlycon=sbi console=ttyS0 pty.legacy_count=0" \
  --initrd /tmp/cap-linux/initramfs.cpio \
  --device "ethernet,at=0x10001000,interrupt=2,io=program:python3 examples/cap-riscv/net-bridge.py" \
  /tmp/cap-linux/build/arch/riscv/boot/Image
```

Add `cap.selftest=1` to `--cmdline` to exit automatically after the self-test instead of entering the interactive BusyBox `ash` console.

## Architecture at a Glance

| Concept | Summary |
| --- | --- |
| **LISP-First IR** | C, C++, Rust, and GNU assembly lower to Clojure-parseable `.lisp`, `.opt.lisp`, `.s.lisp`, and `.s.opt.lisp` artefacts emitted beside `.o` files (`--no-lisp` disables), indexed by `<output>.build.lisp`, `<output>.sbom.lisp`, and `<output>.verdict.axioms`. |
| **Inference & Proofs** | `cap-infer` infers RAII ownership, temporal lifetimes, and spatial bounds on CAP LISP; `cap-prove` discharges contracts, erases proved overflow traps, and validates ELF `.o` code. |
| **Small TCB (`cap-kernel`)** | Zero-search trusted checker (`cap-common`, `cap-common-elf`, `cap-common-riscv` only) that independently verifies `.proof.lisp` and `rv64-refines` certificates; `cap-policy` audits contracts and trust boundaries (see `THREAT_MODEL.md`). |
| **Facts & Origins** | Source origins flow through lowering and optimisation into `--facts` / `--facts-dir` relational streams queried or refactored via `cap-query`. |
| **Deterministic CLI** | Core tools read no dotfiles or hidden environment variables; `--target`, `--abi`, and `--environment` select RV32/RV64/RV64Y/CHERIoT/`-softcaps` from `tables/`. |

## Toolchain Reference

| Binary | Role |
| --- | --- |
| `cap` | Front-end router for builds, checks, conversions, formatting, linting, and `cap <tool>` dispatch (`cap-<tool>`). |
| `cap-cc`, `cap-c++`, `cap-rustc` | Unified GCC/Clang/rustc-compatible drivers with direct `--emit-lisp` support. |
| `cap-compat` | Multi-call drop-in shim (`gcc`, `g++`, `clang`, `as`, `ld`, `ar`, `ranlib`, `nm`, `objcopy`, `objdump`, `readelf`, `strip`, `rustc`, `cargo`). |
| `cap-make` | Declarative CAP LISP builder for CHERIoT RTOS, CHERI-Zephyr, and CheriBSD (`cap make`). |
| `cap-lisp`, `cap-opt` | Type/lease checker + lowerer (`cap-lisp`) and source/assembly/LTO optimiser (`cap-opt`). |
| `cap-infer`, `cap-prove`, `cap-kernel` | Safety inference, proof search + ELF translation validation, and standalone zero-search proof checker. |
| `cap-policy`, `cap-fmt`, `cap-lint` | Trust-boundary auditor (`P001`-`P012`), Clojure-compatible formatter, and CAP LISP / Base Rust linter. |
| `cap-as`, `cap-ld` | RISC-V / RV64Y / CHERIoT assembler (and disassembler) and ELF / firmware / `.so` linker. |
| `cap-lang-cc` (`cap-lang-c++`), `cap-lang-rustc`, `cap-lang-asm` | Direct language importers and exporters between C/C++23, Base Rust, GNU assembly, and CAP LISP. |
| `cap-riscv` | RV32/RV64/RV64Y/CHERIoT simulator (`--sbi`, Sv39-Sv57, PMP, GDB/DAP, WebSocket devices, `cap-riscv bridge`). |
| `cap-inspect`, `cap-query`, `cap-lsp`, `cap-test` | ELF/manifest/code inspector (`cap explain`, `cap targets`), `.facts`/AST query tool, stdio LSP server, and test/fuzz runner. |

## Common Commands

### Build, Check and Convert (`cap`)

```sh
~/cap-tools/cap build --release main.c util.rs --target rv64imac --abi lp64 -o prog
~/cap-tools/cap check main.c util.rs
~/cap-tools/cap convert --to lisp main.c -o main.lisp
~/cap-tools/cap fmt --pretty --clojure main.lisp
~/cap-tools/cap lint main.lisp
```

### Drop-in Compilation (`cap-cc`, `cap-rustc`, `cap-compat`)

```sh
~/cap-tools/cap-cc -O2 -c main.c -o main.o
~/cap-tools/cap-c++ --emit-lisp app.cc -o app.lisp      # stop after emitting .lisp
~/cap-tools/cap-rustc --target riscv64imac-unknown-none-elf --emit-lisp util.rs -o util.lisp
~/cap-tools/cap-compat-gcc --facts-dir build/facts -c main.c -o main.o
~/cap-tools/cap-compat-ar rcs libfoo.a main.o
```

### Safety and Proofs (`cap-infer`, `cap-prove`, `cap-kernel`)

```sh
~/cap-tools/cap-infer main.checked.lisp -o main.inferred.lisp
~/cap-tools/cap-infer --manifest prog.build.lisp
~/cap-tools/cap-prove main.lisp --emit-proofs main.proof.lisp
~/cap-tools/cap-prove upgrade --erase-traps main.inferred.lisp -o main.proven.lisp
~/cap-tools/cap-prove validate --isa rv64imc main.lisp main.o
~/cap-tools/cap-kernel main.proof.lisp
```

### Policy Auditing (`cap-policy`)

```sh
~/cap-tools/cap-policy main.lisp main.proof.lisp
~/cap-tools/cap-policy --manifest --strict prog.build.lisp
~/cap-tools/cap-policy --strict --rules rules.lisp project.lisp
```

### Inspection and Simulation (`cap-inspect`, `cap-query`, `cap-riscv`)

```sh
~/cap-tools/cap-inspect explain L002
~/cap-tools/cap-inspect inspect prog.build.lisp
~/cap-tools/cap-query --manifest prog.build.lisp '(select [f c k] (callee_blame f c k))'
~/cap-tools/cap-query build.facts '(select [id tool command] {:from compilation})'
~/cap-tools/cap-riscv --sbi --target rv64imacy_zicsr_zifencei --memory 256MiB kernel.elf
```

## Licences

CAP is licensed under the **MIT License** - Copyright (c) 2026 3bian Limited and Contributors ([LICENSE](LICENSE)). CAP has zero external Cargo dependencies.

Components, tables, and patches derived from third-party works are attributed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) (which must accompany source and binary distributions): **CHERI-Zephyr** (Apache-2.0), **CHERIoT RTOS** (MIT), **CHERIoT Sail** & **Sail RISC-V** (BSD-2-Clause), **CHERIoT-LLVM** (Apache-2.0 WITH LLVM-exception), **lowRISC CVA6-CHERI** (Solderpad / Apache-2.0), **RISC-V CHERI** & **ELF psABI** specs (CC-BY-4.0), **RISC-V Opcodes** (BSD-3-Clause), and the **Rust Standard Library / Compiler Runtime** linked into host binaries (MIT OR Apache-2.0). CAP is an independent project and is not affiliated with or endorsed by the Rust Foundation, RISC-V International, FSF, LLVM Foundation, or Linux Foundation.

## Papers and Source Map

| Area & Sources | Key References |
| --- | --- |
| `crates/cap-common-riscv/src/capability/{cheriot.rs,y.rs}` | *CHERI Concentrate* (IEEE TC 2019), *CHERI ISA v9*, *CHERIoT* (MICRO 2023) |
| `crates/cap-riscv/` | *CHERI* (ISCA 2014), *Cornucopia* / *Cornucopia Reloaded* (S&P 2020 / ASPLOS 2024) |
| `tables/semantics/riscv.lisp`, `tables/{riscv,cheriot,rvy}*` | *Sail* (POPL 2019) |
| `crates/cap-ld/src/{cheriot.rs,firmware.rs}`, `crates/cap-make/` | *CHERI Compartmentalization* (S&P 2015), *CHERIoT RTOS* (SOSP 2025) |
| `crates/cap-lang-cc/`, `crates/cap-lisp/src/emit/capabilities.rs` | *CheriABI* (ASPLOS 2019), *CHERI C/C++ Guide*, *Cerberus* (POPL 2019) |
| `crates/cap-infer/`, `crates/cap-lisp/src/analyze/`, `tables/contracts/` | *Checked C* (SecDev 2018 / CSF 2022), *RefinedC* (PLDI 2021), *RustBelt* (POPL 2018) |
| `crates/cap-prove/`, `crates/cap-kernel/`, `crates/cap-opt/` | *Proof-Carrying Code* (POPL 1997), *CompCert* (CACM 2009), *seL4 Translation Validation* (PLDI 2013) |
