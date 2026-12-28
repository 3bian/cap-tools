# Compilation Analysis and Proof

CAP is a capability-aware RISC-V (RV32, RV64, RVY, CHERIoT) compiler, safety verifier, firmware builder, and simulator toolchain written in Base Rust with zero external crate dependencies.

## Core Concepts

| Term | Description |
| --- | --- |
| CAP LISP and Assembly LISP | Canonical Clojure-parseable `.lisp`, `.opt.lisp`, `.s.lisp`, and `.s.opt.lisp` IR lowered from C, C++, Rust, and GNU assembly. Compilers emit all 4 stages into the build folder alongside `.o` files by default (`--no-lisp` disables), with entry-point `<output>.build.lisp`, `<output>.sbom.lisp`, and `<output>.verdict.axioms` manifests. |
| Deterministic CLI | Core programs read no dotfiles or environment variables; the command line and named inputs define the build. |
| Facts | Relational `.facts` records (`file`, `compilation`, `origin`, `node`, `verdict`, `enforced_by`, `unsafe_region`, `policy_finding`) emitted with `--facts FILE` (or `--facts-dir DIR` for parallel builds) and queried or refactored with `cap-query`. |
| Formatting & Linting | `cap-fmt` (`cap fmt`) formats CAP LISP into canonical / Clojure-compatible layout; `cap-lint` (`cap lint`) checks CAP LISP (`W001`-`W015`) and Base Rust (`W016`) rules. |
| Kernel | `cap-kernel` is the small, zero-search trusted checker that independently verifies `.proof.lisp` certificates and `rv64-refines` ELF proofs so neither `cap-prove` nor the compiler has to be trusted. |
| Origins | Source-location metadata carried through parsing, lowering, and optimisation so diagnostics, facts, and emitted instructions map back to source lines. |
| Policy | `cap-policy` (also `cap policy`) audits contracts and trust boundaries (`P001`-`P012` plus custom `--rules FILE` rules) so proofs cannot be bypassed with vacuous `:post`, contradictory `:pre`, `(axiom ...)`, `(unsafe {:ignore ...})`, unverified `extern`/`asm`, or missing ELF proofs. |
| Proofs | `cap-prove` searches for proofs of `:pre`, `:post`, and `:total` contracts, upgrades unproven sites, erases proved overflow traps, and writes `.proof.lisp` certificates for `cap-kernel` to check. |
| Safety Inference | `cap-infer` infers RAII ownership, temporal lifetimes, and spatial pointer bounds on CAP LISP and marks remaining sites as `unsafe` regions. |
| Targets | `--target`, `--abi`, and `--environment` select RV32, RV64, CHERI RV64Y (`y`), CHERIoT (`xcheriot`), or software capabilities (`-softcaps`), driven by the data tables under `tables/`. |

## Build & Install

```sh
CARGO_BUILD_JOBS=2 cargo build --workspace --release
mkdir -p ~/cap-tools
./target/release/cap install ~/cap-tools
```

`cap install` copies each distinct binary once into `~/cap-tools` and creates relative symlinks for multi-call aliases (`cap-cc`, `cap-c++`, `cap-rustc`, `cap-lang-c++`, `cap-compat-*`). Run `~/cap-tools/<tool> --help` on any binary for full options.

## Get Started

Run these from the CAP repository root after installing `~/cap-tools`. External OS repositories live under `~/git`:

```sh
mkdir -p ~/git
```

### 1. Live Memory Map Demos

Streams live heap allocations, frees, and hardware protection faults (RV32 PMP, CHERIoT, or CHERI RV64Y) to a browser grid. Start one simulator in one terminal (RV32 PMP, CHERIoT, or CHERI RV64Y), serve the browser page in another, and open `http://127.0.0.1:8000/memory-map.html`:

```sh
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

### 2. CHERIoT RTOS & CHERIoT Rust Demos

Builds and runs upstream CHERIoT RTOS and a mixed Base Rust + C++ example (`hello-rust`) on `cap-riscv`.

```sh
git clone --depth 1 --recurse-submodules --shallow-submodules \
  https://github.com/CHERIoT-Platform/cheriot-rtos.git ~/git/cheriot-rtos

~/cap-tools/cap make run --sdk ~/git/cheriot-rtos/sdk --jobs 2 \
  examples/cheriot-rtos/examples/hello-world/project.lisp

~/cap-tools/cap make run --sdk ~/git/cheriot-rtos/sdk --jobs 2 \
  examples/cheriot-rtos/examples/hello-rust/project.lisp
```

Additional CHERIoT Rust demos live under `examples/cheriot-rtos/examples/` (`rust-entry`, `rust-compartments`, `rust-safety`, `rust-net`).

### 3. CHERIoT RTOS Network Stack Demo

Builds and boots the upstream CHERIoT RTOS network stack (`01.SNTP`) on `cap-riscv` using VirtIO-net and the userspace NAT bridge (`examples/cap-riscv/net-bridge.py`, no root/TAP needed; requires `~/git/cheriot-rtos` from Demo 2).

```sh
git clone --depth 1 --recurse-submodules --shallow-submodules \
  https://github.com/CHERIoT-Platform/network-stack.git ~/git/network-stack

~/cap-tools/cap make run --sdk ~/git/cheriot-rtos/sdk --jobs 2 \
  examples/cheriot-network-stack/examples/01.SNTP/project.lisp
```

Pass `--local-sntp` to `net-bridge.py` for offline DNS/NTP replies.

### 4. CHERI-Zephyr Demo

Builds and runs CHERI-Zephyr samples, RV64Y purecap self-tests, and VirtIO-net networking on `cap-riscv`.

```sh
git clone --depth 1 --branch collab-cheri-v0.5.0 \
  https://github.com/CHERI-Alliance/CHERI-zephyr.git ~/git/cheri-zephyr
git -C ~/git/cheri-zephyr apply "$PWD/examples/zephyr/rvy-0.9.10.patch"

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

### 5. CheriBSD Demo

Builds an RV64Y purecap CheriABI userspace binary and S-mode CheriBSD kernel linked against upstream `CTSRD-CHERI/cheribsd`, then boots it in `cap-riscv --sbi` with a CPIO rootfs and VirtIO-net networking.

```sh
git clone --depth 1 --branch cheri-rv64y-0910 \
  https://github.com/CTSRD-CHERI/cheribsd.git ~/git/cheribsd

~/cap-tools/cap make build --sdk ~/git/cheribsd --jobs 2 \
  examples/cheribsd/project.lisp
~/cap-tools/cap make build --sdk ~/git/cheribsd --build-dir /tmp/cap-cheribsd-build --jobs 2 \
  examples/cheribsd/kernel/project.lisp

(cd examples/cheribsd/rootfs && find . -print0 | LC_ALL=C sort -z | cpio --null -o -H newc --owner 0:0) \
  > /tmp/cap-cheribsd-rootfs.cpio

~/cap-tools/cap-riscv --sbi --target rv64imacy_zicsr_zifencei --memory 256MiB \
  --cmdline "earlycon=sbi console=ttyS0" \
  --initrd /tmp/cap-cheribsd-rootfs.cpio \
  --device "ethernet,at=0x10001000,interrupt=2,io=program:python3 examples/cap-riscv/net-bridge.py" \
  /tmp/cap-cheribsd-build/cheribsd_kernel.elf
```

Add `cap.selftest=1` to `--cmdline` to exit automatically after the self-test instead of entering the interactive `cheribsd#` console.

### 6. Purecap CHERI-Linux 7.1 + BusyBox Demo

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

examples/cheri-linux/build-busybox.sh \
  --linux ~/git/linux --musl ~/git/musl-1.2.6 --busybox ~/git/busybox-1.37.0 \
  --tools ~/cap-tools --jobs 2 /tmp/cap-os-build/cheri-linux/busybox

examples/cheri-linux/make-rootfs.sh \
  /tmp/cap-os-build/cheri-linux/busybox /tmp/cap-os-build/cheri-linux/initramfs.cpio

mkdir -p /tmp/cap-os-build/cheri-linux/build

make -C ~/git/linux O=/tmp/cap-os-build/cheri-linux/build \
  ARCH=riscv CROSS_COMPILE="$HOME/cap-tools/cap-compat-" \
  CC="$HOME/cap-tools/cap-compat-gcc --ignore-temporal --ignore-spatial" \
  tinyconfig

cat examples/cheri-linux/linux.config >> /tmp/cap-os-build/cheri-linux/build/.config

make -C ~/git/linux O=/tmp/cap-os-build/cheri-linux/build \
  ARCH=riscv CROSS_COMPILE="$HOME/cap-tools/cap-compat-" \
  CC="$HOME/cap-tools/cap-compat-gcc --ignore-temporal --ignore-spatial" \
  olddefconfig

make -C ~/git/linux O=/tmp/cap-os-build/cheri-linux/build -j2 \
  ARCH=riscv CROSS_COMPILE="$HOME/cap-tools/cap-compat-" \
  CC="$HOME/cap-tools/cap-compat-gcc --ignore-temporal --ignore-spatial" \
  Image

~/cap-tools/cap-riscv --sbi --target rv64imafdcy_zyhybrid_zicsr_zifencei --memory 256MiB \
  --cmdline "earlycon=sbi console=ttyS0 pty.legacy_count=0 cap.selftest=1" \
  --initrd /tmp/cap-os-build/cheri-linux/initramfs.cpio \
  --device "ethernet,at=0x10001000,interrupt=2,io=program:python3 examples/cap-riscv/net-bridge.py" \
  /tmp/cap-os-build/cheri-linux/build/arch/riscv/boot/Image
```

Omit `cap.selftest=1` from `--cmdline` for an interactive BusyBox `ash` shell.

## Binaries & Common Examples

### `cap`
Drives mixed-language builds, checks, conversions, formatting, linting, diagnostics, and forwards `cap <name>` to `cap-<name>` (such as `cap policy`, `cap make`, `cap prove`, `cap query`). Intermediate LISP files from `build`/`check` are kept in `.cap-build/` (override with `--build-dir DIR`).

```sh
~/cap-tools/cap build main.c util.rs --target rv64imac --abi lp64 -o prog
~/cap-tools/cap build --release --build-dir out-lisp main.c -o prog
~/cap-tools/cap check main.c util.rs
~/cap-tools/cap convert --to lisp main.c -o main.lisp
~/cap-tools/cap convert --to c util.rs -o util.c
~/cap-tools/cap fmt main.lisp
~/cap-tools/cap fmt --pretty --clojure main.lisp
~/cap-tools/cap lint main.lisp
~/cap-tools/cap explain L002
~/cap-tools/cap targets
~/cap-tools/cap install ~/cap-tools
```

### `cap-as`
Assembles CAP Assembly LISP (or GNU assembly with `--gnu`) into ELF objects, or disassembles objects back to assembly LISP.

```sh
~/cap-tools/cap-as --target rv64imac main.s.lisp -o main.o
~/cap-tools/cap-as --gnu --target rv64imac start.S -o start.o
~/cap-tools/cap-as --disassemble main.o -o main.dis.s.lisp
```

### `cap-cc`
Unified GCC/Clang-compatible C and C++ compiler driver (`cap-cc -x c++` or `cap-c++`) supporting direct CAP LISP emission via `--emit-lisp`.

```sh
~/cap-tools/cap-cc -O2 -c main.c -o main.o
~/cap-tools/cap-cc --emit-lisp main.c -o main.lisp
~/cap-tools/cap-c++ --emit-lisp app.cc -o app.lisp
```

### `cap-compat`
Multi-call driver emulating `gcc`, `cc`, `g++`, `c++`, `clang`, `clang++`, `as`, `ld`, `ld.bfd`, `ld.lld`, `ar`, `llvm-ar`, `ranlib`, `llvm-ranlib`, `nm`, `llvm-nm`, `objcopy`, `llvm-objcopy`, `objdump`, `llvm-objdump`, `readelf`, `llvm-readelf`, `strip`, `llvm-strip`, `rustc`, and `cargo` (also runnable as `~/cap-tools/cap-compat <tool> ...`), including `--emit-lisp` on compiler/assembler aliases.

```sh
~/cap-tools/cap-compat-gcc -c main.c -o main.o
~/cap-tools/cap-compat-gcc --facts-dir build/facts -c main.c -o main.o
~/cap-tools/cap-compat-clang++ -c app.cc -o app.o
~/cap-tools/cap-compat-ar rcs libfoo.a main.o
~/cap-tools/cap-compat-cargo build
```

### `cap-inspect`
Explains diagnostic codes (`cap explain`), lists supported targets (`cap targets`), and inspects ELF objects/executables, thin and regular `.a` archives, `.cap.lisp` sections, `<output>.build.lisp`, `<output>.sbom.lisp`, and `<output>.verdict.axioms` manifests.

```sh
~/cap-tools/cap-inspect explain L002
~/cap-tools/cap-inspect targets
~/cap-tools/cap-inspect inspect prog.build.lisp
```

### `cap-lsp`
Language Server Protocol (`stdio` JSON-RPC) server backed by paged `LineIndex` and `FormIndex` for live CAP LISP syntax/contract diagnostics, hover, and go-to-definition (`~/cap-tools/cap lsp`).

```sh
~/cap-tools/cap-lsp
```

### `cap-infer`
Infers RAII ownership, temporal lifetimes, and spatial pointer bounds over checked CAP LISP.

```sh
~/cap-tools/cap-infer main.checked.lisp -o main.inferred.lisp
~/cap-tools/cap-infer --facts infer.facts main.checked.lisp -o main.inferred.lisp
```

### `cap-kernel`
Small zero-search checker that independently verifies `.proof.lisp` certificates emitted by `cap-prove` or written by hand.

```sh
~/cap-tools/cap-kernel main.proof.lisp
```

### `cap-lang-asm`
Imports GNU RISC-V / RVY / CHERIoT assembly (`.s`/`.S`) into CAP Assembly LISP and exports back to GNU assembly.

```sh
~/cap-tools/cap-lang-asm import start.S -o start.s.lisp
~/cap-tools/cap-lang-asm export start.s.lisp -o start.out.s
```

### `cap-lang-cc`
Imports C or C++23 into CAP LISP (with automatic safety inference) and exports CAP LISP back to C or C++ (alias: `cap-lang-c++`, or pass `--language c++`).

```sh
~/cap-tools/cap-lang-cc import main.c -o main.lisp
~/cap-tools/cap-lang-c++ import app.cc -o app.lisp
~/cap-tools/cap-lang-cc export main.lisp -o main.out.c
~/cap-tools/cap-lang-c++ export app.lisp -o app.out.cc
```

### `cap-lang-rustc`
Imports Base Rust (2021/2024) into CAP LISP and exports CAP LISP back to Rust.

```sh
~/cap-tools/cap-lang-rustc import util.rs -o util.lisp
~/cap-tools/cap-lang-rustc export util.lisp -o util.out.rs
```

### `cap-ld`
Links RISC-V / RVY / CHERIoT ELF objects and archives into static executables, shared objects, raw binaries, or CHERIoT firmware images.

```sh
~/cap-tools/cap-ld main.o util.o -o prog
~/cap-tools/cap-ld --raw start.o main.o -o firmware.bin
```

### `cap-lisp`
Type-checks, lease-checks, lowers, and emits assembly LISP (`.s.lisp`) from CAP LISP (`.lisp`).

```sh
~/cap-tools/cap-lisp check --target rv64imac main.lisp -o main.checked.lisp
~/cap-tools/cap-lisp --target rv64imac main.lisp -o main.s.lisp
```

### `cap-make`
Builds and runs CHERIoT RTOS, CHERI-Zephyr, and CheriBSD firmware directly from CAP LISP project files (no CMake/Ninja/awk/linker scripts). Also available as `~/cap-tools/cap make`.

```sh
~/cap-tools/cap-make check project.lisp
~/cap-tools/cap-make build --jobs 2 project.lisp
~/cap-tools/cap-make run --sdk ~/git/cheriot-rtos/sdk --jobs 2 project.lisp
~/cap-tools/cap-make size project.lisp
```

### `cap-opt`
Optimises source, lowered, or assembly LISP (automatically run by `~/cap-tools/cap build --release`).

```sh
~/cap-tools/cap-opt --target rv64imac main.lisp -o main.opt.lisp
~/cap-tools/cap-opt --target rv64imac main.s.lisp -o main.s.opt.lisp
```

### `cap-fmt` & `cap-lint`
Standalone CAP LISP formatter (`~/cap-tools/cap fmt`) and CAP LISP / Base Rust linter (`~/cap-tools/cap lint`).

```sh
~/cap-tools/cap-fmt --pretty --clojure main.lisp
~/cap-tools/cap-lint main.lisp
~/cap-tools/cap-lint --rust crates/cap/src/main.rs
```

### `cap-policy`
Audits CAP LISP contracts, proofs, and trust boundaries (`P001`-`P012` plus custom `--rules FILE` rules), emitting diagnostics and optional `.facts` records. Also available as `~/cap-tools/cap policy`.

```sh
~/cap-tools/cap-policy main.lisp main.proof.lisp
~/cap-tools/cap-policy --strict --rules rules.lisp project.lisp
~/cap-tools/cap-policy --facts policy.facts main.lisp
```

### `cap-prove`
Proves `:pre`/`:post`/`:total` contracts, discharges `cap-infer` `:unproven` sites (`upgrade`), erases proved overflow traps (`--erase-traps`), and validates compiled ELF `.o` machine code (`validate`).

```sh
~/cap-tools/cap-prove main.lisp --emit-proofs main.proof.lisp
~/cap-tools/cap-prove upgrade --erase-traps main.inferred.lisp -o main.proven.lisp
~/cap-tools/cap-prove validate --isa rv64imc main.lisp main.o
```

### `cap-query`
Queries `.facts` streams or `.lisp` ASTs (`--source`), runs structural edits, and applies diagnostic auto-fixes (`--fix`).

```sh
~/cap-tools/cap-query build.facts '(select [id tool command] {:from compilation})'
~/cap-tools/cap-query --source main.lisp '(select [id head] {:from node, :where (eq head "defn")})'
```

### `cap-rustc`
Unified `rustc`-compatible Base Rust compiler driver supporting direct CAP LISP emission via `--emit-lisp` or `--emit=lisp`.

```sh
~/cap-tools/cap-rustc --target riscv64imac-unknown-none-elf --emit-lisp util.rs -o util.lisp
```

### `cap-riscv`
Simulates RV32/RV64/RVY/CHERIoT ELF binaries and S-mode OS kernels (`--sbi`) with Sv39/Sv48/Sv57 + CHERI PTEs, PMP, UART, timers, traces, GDB/DAP capability debugging, WebSocket/socket devices, and host GPIO/I2C/SPI bridging (`cap-riscv bridge`).

```sh
~/cap-tools/cap-riscv --target rv64imacy_zicsr_zifencei --privileges m firmware.elf
~/cap-tools/cap-riscv --sbi --target rv64imacy_zicsr_zifencei --memory 256MiB kernel.elf
~/cap-tools/cap-riscv --dry-run --privileges mu examples/cap-riscv/asm/memory-map/main.elf
~/cap-tools/cap-riscv bridge gpio gpiochip0 --out 0=17 --channel leds
```

### `cap-test`
Generates coverage tests, tables, runtime sources, and runs acid/bootstrap checks.

```sh
~/cap-tools/cap-test check --root . tests/crates/cap-common/coverage.lisp tests/crates/cap-common/generated/covers.lisp
~/cap-tools/cap-test tables .
```

## Licences

Compilation Analysis and Proof (CAP) is licensed under the **MIT License** - Copyright (c) 2026 3bian Limited and Contributors (see `LICENSE`). CAP has zero external Cargo crate dependencies.

This repository and compiled host binaries include, link, adapt, or embed components, tables, and patches derived from third-party works (full license texts, copyright holders, and attribution notices are in `THIRD_PARTY_NOTICES.md`, which must accompany source and binary distributions):

- **CHERI-Zephyr** (`CHERI-Alliance/CHERI-zephyr`, `examples/zephyr/rvy-0.9.10.patch`) - Apache-2.0
- **CHERIoT RTOS** (`CHERIoT-Platform/cheriot-rtos`, firmware loader table, example manifests & patches) - MIT
- **CHERIoT Sail Model** (`CHERIoT-Platform/cheriot-sail`, embedded CHERIoT encodings & semantics) - BSD-2-Clause
- **CHERIoT-LLVM** (`CHERIoT-Platform/llvm-project`, CHERIoT atomic encodings, attributes & C/C++ preprocessor tables) - Apache-2.0 WITH LLVM-exception
- **lowRISC CVA6-CHERI** (`lowRISC/cva6-cheri`, RVY 0.9.10-draft encoding reference) - Solderpad Hardware License / Apache-2.0
- **RISC-V CHERI Specification** (`riscv/riscv-cheri`, RVY capability & semantics reference) - CC-BY-4.0
- **RISC-V ELF psABI Specification** (`riscv-non-isa/riscv-elf-psabi-doc`, relocations & ABI reference) - CC-BY-4.0
- **RISC-V Opcodes** (`riscv/riscv-opcodes`, embedded instruction/operand/CSR tables) - BSD-3-Clause
- **Rust Standard Library & Compiler Runtime** (`rust-lang/rust`: `std`, `alloc`, `core`, `compiler_builtins`, linked into compiled host binaries) - MIT OR Apache-2.0 (LLVM runtime components under Apache-2.0 WITH LLVM-exception)
- **Sail RISC-V Model** (`riscv/sail-riscv`, embedded instruction semantics) - BSD-2-Clause

CAP is an independent project by 3bian Limited and Contributors and is not affiliated with, sponsored by, or endorsed by the Rust Foundation, RISC-V International, the Free Software Foundation, the LLVM Foundation, or the Linux Foundation.

## Papers & Source Map

- `crates/cap-common-riscv/src/capability/{cheriot.rs,y.rs}` - CHERIoT 64-bit and RVY 128-bit compressed bounds, exponents, and representability (*CHERI Concentrate*, IEEE TC 2019; *CHERI ISA v9*; *CHERIoT*, MICRO 2023).
- `crates/cap-riscv/` - Cycle/instruction simulator with tagged memory, CHERIoT revocation shadow, and PMP (*CHERI*, ISCA 2014; *Cornucopia* / *Cornucopia Reloaded*, S&P 2020 / ASPLOS 2024).
- `tables/semantics/riscv.lisp`, `tables/riscv/`, `tables/{cheriot,rvy}.lisp` - Sail-derived declarative ISA encodings and operational semantics (*Sail*, POPL 2019).
- `crates/cap-ld/src/{cheriot.rs,firmware.rs}`, `crates/cap-lisp/src/emit/asm/compartment.rs`, `crates/cap-make/` - Sealed compartment ABI, export/import tables, and declarative firmware linking (*CHERI Compartmentalization*, S&P 2015; *CHERIoT RTOS*, SOSP 2025).
- `crates/cap-lang-cc/`, `crates/cap-lisp/src/emit/capabilities.rs` - Purecap C/C++ pointer provenance, subobject bounds, and psABI lowering (*CheriABI*, ASPLOS 2019; *CHERI C/C++ Programming Guide*; *Cerberus*, POPL 2019).
- `crates/cap-infer/`, `tables/contracts/` - Automated spatial/temporal/RAII inference, `:counted-by` bounds, and `unsafe_region` blame tracking (*Checked C*, SecDev 2018 / CSF 2022; *RefinedC*, PLDI 2021).
- `crates/cap-lisp/src/analyze/` - Ownership, mutable/shared lease checking, and `unsafe` boundary isolation (*RustBelt*, POPL 2018).
- `crates/cap-prove/`, `crates/cap-kernel/`, `crates/cap-opt/` - Proof-carrying contracts, zero-search certificate checking, and machine-code translation validation (*Proof-Carrying Code*, POPL 1997; *CompCert*, CACM 2009; *seL4 Translation Validation*, PLDI 2013).
