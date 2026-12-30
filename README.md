# Compilation Analysis and Proof (CAP)

**CAP** is a capability-aware RISC-V (`RV32`, `RV64`, `CHERI RV64Y`, `CHERIoT`) compiler, safety verifier, firmware builder, and simulator toolchain written in **Base Rust** (a restricted, zero-`unsafe`, zero-dependency Rust subset).

## Compilation Pipeline

1. **Lower to CAP LISP:** C, C++, Rust, and GNU assembly lower into CAP LISP (`.lisp`) IR.
2. **Infer & Prove:** `cap-infer` infers ownership, lifetimes, and spatial bounds; `cap-prove` discharges contracts and generates proofs.
3. **Check & Audit:** `cap-kernel` independently verifies proofs in a zero-search TCB, and `cap-policy` audits trust boundaries.
4. **Lower & Optimize:** `cap-lisp` checks types and leases while lowering IR; `cap-opt` runs source, assembly, and LTO optimizations.
5. **Assemble & Link:** `cap-as` and `cap-ld` produce RISC-V, RV64Y, or CHERIoT ELF binaries, firmware, and shared libraries.
6. **Simulate:** `cap-riscv` executes the resulting binaries with full privilege, MMU, and device support.

---

## Build & Install

Requires **Rust 1.85+** (edition 2024).

```bash
mkdir -p ~/git
git clone https://github.com/3bian/cap-tools.git ~/git/cap-tools
cd ~/git/cap-tools

# Build and install binaries + multi-call symlinks (cap-cc, cap-c++, cap-rustc, cap-compat-*)
cargo build --workspace --release --jobs "$(nproc)"
mkdir -p ~/cap-tools
./target/release/cap install ~/cap-tools

# Add to PATH (add this line to your ~/.bashrc or ~/.zshrc to persist)
export PATH="$HOME/cap-tools:$PATH"
```

Verify the installation:

```bash
cap --help
cap targets
cargo test --workspace
```

---

## Quick Start

Compile, verify, and audit a mixed C + Base Rust program in four steps:

```bash
# 1. Build a release binary for RV64
cap build --release main.c util.rs --target rv64imac --abi lp64 -o prog

# 2. Emit CAP LISP IR and infer ownership, lifetimes, and spatial bounds
cap convert --to lisp main.c -o main.lisp
cap-infer main.lisp -o main.inferred.lisp

# 3. Generate proofs and independently verify them with the zero-search kernel
cap-prove main.inferred.lisp --emit-proofs main.proof.lisp
cap-kernel main.proof.lisp

# 4. Audit trust boundaries against policy rules
cap-policy --manifest --strict prog.build.lisp
```

---

## Architecture at a Glance

### LISP-First IR

C, C++, Rust, and GNU assembly lower to Clojure-parseable `.lisp`, `.opt.lisp`, `.s.lisp`, and `.s.opt.lisp` artifacts emitted beside `.o` files (`--no-lisp` disables), indexed by `<output>.build.lisp`, `<output>.sbom.lisp`, and `<output>.verdict.axioms`.

### Inference & Proofs

`cap-infer` infers RAII ownership, temporal lifetimes, and spatial bounds on CAP LISP; `cap-prove` discharges contracts, erases proved overflow traps, and validates ELF `.o` code.

### Small TCB (`cap-kernel`)

Zero-search trusted checker (`cap-common`, `cap-common-elf`, `cap-common-riscv` only) that independently verifies `.proof.lisp` and `rv64-refines` certificates; `cap-policy` audits contracts and trust boundaries (see `THREAT_MODEL.md`).

### Facts & Origins

Source origins flow through lowering and optimization into `--facts` / `--facts-dir` relational streams queried or refactored via `cap-query`.

### Deterministic CLI

Core tools read no dotfiles or hidden environment variables; `--target`, `--abi`, and `--environment` select RV32/RV64/RV64Y/CHERIoT/`-softcaps` from `tables/`.

---

## Demos

Run all demos from `~/git/cap-tools` with `~/cap-tools` in your `PATH`. Upstream checkouts live in `~/git`.

> **Simulator tip:** In any interactive `cap-riscv` console, type `poweroff` or `exit` to shut down cleanly, or press **Ctrl-A** then **x** to quit immediately.

### 1. Live Memory Map (Browser)

Streams live heap allocations, frees, and hardware faults (RV32 PMP, CHERIoT, or RV64Y) to a browser grid. Start one simulator below, serve the page, and open `http://127.0.0.1:8000/memory-map.html`:

```bash
# Pick one target: RV32 PMP, CHERIoT, or CHERI RV64Y
cap-riscv --privileges mu \
  --device uart,at=0x10001000,io=websocket-listen:9104 \
  examples/cap-riscv/asm/memory-map/main.elf

cap-riscv --target rv32emc_xcheriot \
  --device uart,at=0x10001000,io=websocket-listen:9104 \
  examples/cap-riscv/asm/memory-map-cheriot/main.elf

cap-riscv --target rv64imacy_zicsr_zifencei \
  --device uart,at=0x10001000,io=websocket-listen:9104 \
  examples/cap-riscv/asm/memory-map-cheri/main.elf

# In a second terminal:
python3 -m http.server 8000 --directory examples/cap-riscv/browser
```

### 2. CHERIoT RTOS & CHERIoT Rust

Builds and runs upstream CHERIoT RTOS and a mixed Base Rust + C++ firmware (`hello-rust`) on `cap-riscv` (more Rust examples live in `examples/cheriot-rtos/examples/`):

```bash
git clone --depth 1 --recurse-submodules --shallow-submodules \
  https://github.com/CHERIoT-Platform/cheriot-rtos.git ~/git/cheriot-rtos

cap make run --sdk ~/git/cheriot-rtos/sdk --jobs "$(nproc)" \
  examples/cheriot-rtos/examples/hello-world/project.lisp

cap make run --sdk ~/git/cheriot-rtos/sdk --jobs "$(nproc)" \
  examples/cheriot-rtos/examples/hello-rust/project.lisp
```

### 3. CHERIoT RTOS Network Stack (01.SNTP)

Builds and boots the upstream CHERIoT network stack with VirtIO-net and the userspace NAT bridge (`examples/cap-riscv/net-bridge.py`, no root/TAP needed; requires `~/git/cheriot-rtos` from Demo 2; pass `--local-sntp` to `net-bridge.py` for offline DNS/NTP):

```bash
git clone --depth 1 --recurse-submodules --shallow-submodules \
  https://github.com/CHERIoT-Platform/network-stack.git ~/git/network-stack

cap make run --sdk ~/git/cheriot-rtos/sdk --jobs "$(nproc)" \
  examples/cheriot-network-stack/examples/01.SNTP/project.lisp
```

### 4. CHERI-Zephyr

Builds and runs CHERI-Zephyr samples, RV64Y purecap self-tests, and VirtIO-net DHCP/ping on `cap-riscv`:

```bash
git clone --depth 1 --branch collab-cheri-v0.5.0 \
  https://github.com/CHERI-Alliance/CHERI-zephyr.git ~/git/cheri-zephyr
patch -d ~/git/cheri-zephyr -p1 < examples/zephyr/rvy-0.9.10.patch

cap make run --sdk ~/git/cheri-zephyr --jobs "$(nproc)" \
  examples/zephyr/samples/hello-world/project.lisp
cap make run --sdk ~/git/cheri-zephyr --jobs "$(nproc)" \
  examples/zephyr/apps/cheri-selftest/project.lisp

cap make build --sdk ~/git/cheri-zephyr --build-dir /tmp/cap-zephyr-cheri-net --jobs "$(nproc)" \
  examples/zephyr/apps/cheri-net/project.lisp
cap-riscv --target rv64imacy_zicsr_zifencei --privileges m --steps 40000000 \
  --device "ethernet,at=0x10001000,interrupt=2,io=program:python3 examples/cap-riscv/net-bridge.py" \
  /tmp/cap-zephyr-cheri-net/zephyr_cheri_net.elf
```

### 5. Purecap CheriBSD

Builds an RV64Y purecap CheriABI userspace binary and S-mode CheriBSD kernel against `CTSRD-CHERI/cheribsd`, then boots in `cap-riscv --sbi` with a CPIO rootfs and VirtIO-net networking (all helper scripts are strict POSIX `/bin/sh`):

```sh
git clone --depth 1 --branch cheri-rv64y-0910 \
  https://github.com/CTSRD-CHERI/cheribsd.git ~/git/cheribsd

cap make build --sdk ~/git/cheribsd --build-dir /tmp/cap-cheribsd/user --jobs "$(nproc)" \
  examples/cheribsd/project.lisp
cap make build --sdk ~/git/cheribsd --build-dir /tmp/cap-cheribsd/kernel --jobs "$(nproc)" \
  examples/cheribsd/kernel/project.lisp

./examples/cheribsd/make-rootfs.sh /tmp/cap-cheribsd/rootfs.cpio
./examples/cheribsd/run-cheribsd.sh /tmp/cap-cheribsd/kernel/cheribsd_kernel.elf \
  /tmp/cap-cheribsd/rootfs.cpio            # interactive cheribsd# console (add --selftest for auto-exit)
```

### 6. Purecap CHERI-Linux 7.1 + BusyBox

Builds purecap CHERI-Linux 7.1 (`CONFIG_CHERI_UABI_AND_KERNEL`), purecap RV64Y musl 1.2.6, and static purecap RV64Y BusyBox 1.37.0 using `cap-tools`, verifies Alpine tarball SHA-256 checksums (`examples/cheri-linux/SHA256SUMS`), and boots in `cap-riscv --sbi` with BusyBox `ash` and VirtIO-net networking:

```sh
# Host packages for Kbuild generators and archive unpacking
sudo apt install build-essential bc bison flex cpio python3 bzip2 curl patch git

# 1. Clone CHERI-Linux into ~/git/cheri-linux and fetch/verify/patch musl + BusyBox
git clone --depth 1 --branch codasip-cheri-riscv-7.1 \
  https://github.com/CHERI-Alliance/linux.git ~/git/cheri-linux
./examples/cheri-linux/fetch-sources.sh ~/git /tmp/cap-linux/downloads

# 2. Build purecap musl 1.2.6 + static purecap BusyBox 1.37.0 (via cap-compat-gcc --sysroot)
./examples/cheri-linux/build-userspace.sh --linux ~/git/cheri-linux --repos ~/git \
  --build /tmp/cap-linux --jobs "$(nproc)"
./examples/cheri-linux/make-rootfs.sh /tmp/cap-linux/rootfs /tmp/cap-linux/initramfs.cpio

# 3. Build purecap CHERI-Linux 7.1 kernel Image directly with Kbuild + cap-compat-*
make -C ~/git/cheri-linux O=/tmp/cap-linux/build ARCH=riscv CROSS_COMPILE="$HOME/cap-tools/cap-compat-" tinyconfig
cat examples/cheri-linux/linux.config >> /tmp/cap-linux/build/.config
make -C ~/git/cheri-linux O=/tmp/cap-linux/build ARCH=riscv CROSS_COMPILE="$HOME/cap-tools/cap-compat-" olddefconfig
make -C ~/git/cheri-linux O=/tmp/cap-linux/build -j"$(nproc)" \
  ARCH=riscv CROSS_COMPILE="$HOME/cap-tools/cap-compat-" KCFLAGS="--ignore-temporal --ignore-spatial" Image

# 4. Boot in cap-riscv (pass --selftest to exit after self-test)
./examples/cheri-linux/run-linux.sh /tmp/cap-linux/build/arch/riscv/boot/Image \
  /tmp/cap-linux/initramfs.cpio
```

---

## Toolchain Reference

### `cap`

Front-end router for builds, checks, conversions, formatting, linting, and `cap <tool>` dispatch (`cap-<tool>`).

### `cap-cc`, `cap-c++`, `cap-rustc`

Unified GCC/Clang/rustc-compatible drivers with direct `--emit-lisp` support.

### `cap-compat`

Multi-call drop-in shim (`gcc`, `g++`, `clang`, `as`, `ld`, `ar`, `ranlib`, `nm`, `objcopy`, `objdump`, `readelf`, `strip`, `rustc`, `cargo`).

### `cap-make`

Declarative CAP LISP builder for CHERIoT RTOS, CHERI-Zephyr, and CheriBSD (`cap make`).

### `cap-lisp`, `cap-opt`

Type/lease checker and lowerer (`cap-lisp`) alongside the source, assembly, and LTO optimizer (`cap-opt`).

### `cap-infer`, `cap-prove`, `cap-kernel`

Safety inference, proof search with ELF translation validation, and the standalone zero-search proof checker.

### `cap-policy`, `cap-fmt`, `cap-lint`

Trust-boundary auditor (`P001`-`P012`), Clojure-compatible formatter, and CAP LISP / Base Rust linter.

### `cap-as`, `cap-ld`

RISC-V / RV64Y / CHERIoT assembler (and disassembler) and ELF / firmware / `.so` linker.

### `cap-lang-cc` (`cap-lang-c++`), `cap-lang-rustc`, `cap-lang-asm`

Direct language importers and exporters between C/C++23, Base Rust, GNU assembly, and CAP LISP.

### `cap-riscv`

RV32/RV64/RV64Y/CHERIoT simulator (`--sbi`, Sv39-Sv57, PMP, GDB/DAP, WebSocket devices, `cap-riscv bridge`).

### `cap-inspect`, `cap-query`, `cap-lsp`, `cap-test`

ELF/manifest/code inspector (`cap explain`, `cap targets`), `.facts`/AST query tool, stdio LSP server, and test/fuzz runner.

---

## Common Commands

### Build, Check & Convert (`cap`)

```bash
cap build --release main.c util.rs --target rv64imac --abi lp64 -o prog
cap check main.c util.rs
cap convert --to lisp main.c -o main.lisp
cap fmt --pretty --clojure main.lisp
cap lint main.lisp
```

### Drop-in Compilation (`cap-cc`, `cap-rustc`, `cap-compat`)

```bash
cap-cc -O2 -c main.c -o main.o
cap-c++ --emit-lisp app.cc -o app.lisp      # stop after emitting .lisp
cap-rustc --edition 2024 --target riscv64imac-unknown-none-elf --emit-lisp util.rs -o util.lisp
cap-compat-gcc --facts-dir build/facts -c main.c -o main.o
cap-compat-ar rcs libfoo.a main.o
```

### Safety & Proofs (`cap-infer`, `cap-prove`, `cap-kernel`)

```bash
cap-infer main.checked.lisp -o main.inferred.lisp
cap-infer --manifest prog.build.lisp
cap-prove main.lisp --emit-proofs main.proof.lisp
cap-prove upgrade --erase-traps main.inferred.lisp -o main.proven.lisp
cap-prove validate --isa rv64imc main.lisp main.o
cap-kernel main.proof.lisp
```

### Policy Auditing (`cap-policy`)

```bash
cap-policy main.lisp main.proof.lisp
cap-policy --manifest --strict prog.build.lisp
cap-policy --strict --rules rules.lisp project.lisp
```

### Inspection & Simulation (`cap-inspect`, `cap-query`, `cap-riscv`)

```bash
cap-inspect explain L002
cap-inspect inspect prog.build.lisp
cap-query --manifest prog.build.lisp '(select [callee count tier] {:from callee_blame})'
cap-query build.facts '(select [id tool command] {:from compilation})'
cap-riscv --sbi --target rv64imacy_zicsr_zifencei --memory 256MiB kernel.elf
```

---

## Papers & Source Map

- **Capability Encoding** (`crates/cap-common-riscv/src/capability/{cheriot.rs,y.rs}`): CHERI Concentrate (IEEE TC 2019), CHERI ISA v9, CHERIoT (MICRO 2023).
- **Simulator & Revocation** (`crates/cap-riscv/`): CHERI (ISCA 2014), Cornucopia / Cornucopia Reloaded (S&P 2020 / ASPLOS 2024).
- **ISA Semantics** (`tables/semantics/riscv.lisp`, `tables/{riscv,cheriot,rvy}*`): Sail (POPL 2019).
- **Compartmentalisation & Linking** (`crates/cap-ld/src/{cheriot.rs,firmware.rs}`, `crates/cap-make/`): CHERI Compartmentalization (S&P 2015), CHERIoT RTOS (SOSP 2025).
- **C/C++ & Capability Lowering** (`crates/cap-lang-cc/`, `crates/cap-lisp/src/emit/capabilities.rs`): CheriABI (ASPLOS 2019), CHERI C/C++ Guide, Cerberus (POPL 2019).
- **Safety Inference & Contracts** (`crates/cap-infer/`, `crates/cap-lisp/src/analyze/`, `tables/contracts/`): Checked C (SecDev 2018 / CSF 2022), RefinedC (PLDI 2021), RustBelt (POPL 2018).
- **Proofs & Translation Validation** (`crates/cap-prove/`, `crates/cap-kernel/`, `crates/cap-opt/`): Proof-Carrying Code (POPL 1997), CompCert (CACM 2009), seL4 Translation Validation (PLDI 2013).

---

## Licences

CAP is licensed under the **MIT License** - Copyright (c) 2026 3bian Limited and Contributors (`LICENSE`). CAP has zero external Cargo dependencies.

Components, tables, and patches derived from third-party works are attributed in `THIRD_PARTY_NOTICES.md` (which must accompany source and binary distributions): CHERI-Zephyr (Apache-2.0), CHERIoT RTOS (MIT), CHERIoT Sail & Sail RISC-V (BSD-2-Clause), CHERIoT-LLVM (Apache-2.0 WITH LLVM-exception), lowRISC CVA6-CHERI (Solderpad / Apache-2.0), RISC-V CHERI & ELF psABI specs (CC-BY-4.0), RISC-V Opcodes (BSD-3-Clause), and the Rust Standard Library / Compiler Runtime linked into host binaries (MIT OR Apache-2.0). CAP is an independent project and is not affiliated with or endorsed by the Rust Foundation, RISC-V International, FSF, LLVM Foundation, or Linux Foundation.
