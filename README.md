# Compilation Analysis and Proof (CAP)

CAP is a capability-aware RISC-V (RV32, RV64, RVY, CHERIoT) compiler, safety verifier, firmware builder, and simulator toolchain written in Base Rust with zero external crate dependencies.

## Core Concepts

- **Cap LISP (`.lisp`) & Assembly LISP (`.s.lisp`)**: Every frontend (C, C++, Rust, GNU assembly) lowers to canonical Clojure-parseable Cap LISP or Cap Assembly LISP, enabling uniform checking, optimisation, transpilation, and disassembly. `cap build` and `cap check` persist formatted, Clojure-parseable `.lisp` files in `.cap-build/` (overridable via `--build-dir`).
- **Facts (`.facts`)**: Structured relational records emitted by converters, inference, compiler passes, and builds (`file`, `compilation`, `origin`, `node`, `verdict`, `unsafe_region`, etc.). Pass `--facts FILE` to record them and query or refactor over them with `cap-query`.
- **Origins**: Source-provenance metadata preserved across parsing, lowering, and optimisation so diagnostics, facts, and emitted instructions map back to exact source locations.
- **Safety Inference & Proof Certificates**: `cap-infer` automatically infers ownership/RAII, temporal lifetimes, and spatial pointer bounds on Cap LISP. `cap-prove` discharges formal contracts (`:pre`, `:post`, `:total`), upgrades unproven sites, erases proved overflow traps, and emits `.proof.lisp` certificates independently checked by the small, zero-search `cap-kernel`.
- **Capabilities & Targets**: First-class target selection (`--target`, `--abi`, `--environment`) across standard RV32/RV64, CHERI RV64Y (`y`), CHERIoT (`xcheriot`), and software-emulated capabilities (`-softcaps`), all driven by data tables under `tables/`.
- **Deterministic CLI**: Core Cap programs read no dotfiles or environment variables; the command line and named inputs are the entire build specification.

---

## Build & Install

```sh
CARGO_BUILD_JOBS=2 cargo build --workspace --release
mkdir -p ~/cap-tools
./target/release/cap install ~/cap-tools
```

`cap install` copies each distinct binary once into `~/cap-tools` and creates relative symlinks for multi-call aliases (`cap-lang-c++`, `cap-as-riscv*`, `cap-compat-*`). Run `~/cap-tools/<tool> --help` on any binary for full options.

---

## Binaries & Common Examples

### `cap` - Toolchain Driver
Drives mixed-language builds, checks, conversions, formatting, linting, diagnostics, and forwards `cap <name>` to `cap-<name>`. Intermediate LISP files from `build`/`check` are kept in `.cap-build/` (override with `--build-dir DIR`).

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

### `cap-as` (`cap-as-riscv`, `cap-as-riscv-y`, `cap-as-riscv-cheriot`) - Assembler & Disassembler
Assembles Cap Assembly LISP (or GNU assembly with `--gnu`) into ELF objects, or disassembles objects back to assembly LISP.

```sh
~/cap-tools/cap-as --target rv64imac main.s.lisp -o main.o
~/cap-tools/cap-as --gnu --target rv64imac start.S -o start.o
~/cap-tools/cap-as --disassemble main.o -o main.dis.s.lisp
```

### `cap-compat` (`cap-compat-gcc`, `cap-compat-clang`, `cap-compat-cargo`, ...) - Drop-in Toolchain Drivers
Multi-call driver emulating `gcc`, `cc`, `g++`, `c++`, `clang`, `clang++`, `as`, `ld`, `ld.bfd`, `ld.lld`, `ar`, `llvm-ar`, `ranlib`, `llvm-ranlib`, `nm`, `llvm-nm`, `objcopy`, `llvm-objcopy`, `rustc`, and `cargo` (also runnable as `~/cap-tools/cap-compat <tool> ...`).

```sh
~/cap-tools/cap-compat-gcc -c main.c -o main.o
~/cap-tools/cap-compat-clang++ -c app.cc -o app.o
~/cap-tools/cap-compat-ar rcs libfoo.a main.o
~/cap-tools/cap-compat-cargo build
```

### `cap-infer` - Safety Inference
Infers RAII ownership, temporal lifetimes, and spatial pointer bounds over checked Cap LISP.

```sh
~/cap-tools/cap-infer main.checked.lisp -o main.inferred.lisp
~/cap-tools/cap-infer --facts infer.facts main.checked.lisp -o main.inferred.lisp
```

### `cap-kernel` - Trusted Proof Checker
Small zero-search checker that independently verifies `.proof.lisp` certificates emitted by `cap-prove` or written by hand.

```sh
~/cap-tools/cap-kernel main.proof.lisp
```

### `cap-lang-asm` - GNU Assembly Converter
Imports GNU RISC-V / RVY / CHERIoT assembly (`.s`/`.S`) into Cap Assembly LISP and exports back to GNU assembly.

```sh
~/cap-tools/cap-lang-asm import start.S -o start.s.lisp
~/cap-tools/cap-lang-asm export start.s.lisp -o start.out.s
```

### `cap-lang-cc` / `cap-lang-c++` - C & C++ Converter
Imports C or C++23 into Cap LISP (with automatic safety inference) and exports Cap LISP back to C or C++. Invoked as `cap-lang-c++` (or with `--language c++`) for C++.

```sh
~/cap-tools/cap-lang-cc import main.c -o main.lisp
~/cap-tools/cap-lang-c++ import app.cc -o app.lisp
~/cap-tools/cap-lang-cc export main.lisp -o main.out.c
~/cap-tools/cap-lang-c++ export app.lisp -o app.out.cc
```

### `cap-lang-rustc` - Base Rust Converter
Imports Base Rust (2021/2024) into Cap LISP and exports Cap LISP back to Rust.

```sh
~/cap-tools/cap-lang-rustc import util.rs -o util.lisp
~/cap-tools/cap-lang-rustc export util.lisp -o util.out.rs
```

### `cap-ld` - Linker
Links RISC-V / RVY / CHERIoT ELF objects and archives into static executables, shared objects, raw binaries, or CHERIoT firmware images.

```sh
~/cap-tools/cap-ld main.o util.o -o prog
~/cap-tools/cap-ld --raw start.o main.o -o firmware.bin
```

### `cap-lisp` - Cap LISP Compiler
Type-checks, lease-checks, lowers, and emits assembly LISP (`.s.lisp`) from Cap LISP (`.lisp`).

```sh
~/cap-tools/cap-lisp check --target rv64imac main.lisp -o main.checked.lisp
~/cap-tools/cap-lisp --target rv64imac main.lisp -o main.s.lisp
```

### `cap-make` - Firmware Build System
Builds and runs CHERIoT RTOS and CHERI-Zephyr firmware directly from Cap LISP project files (no CMake/Ninja/linker scripts). Also available as `~/cap-tools/cap make`.

```sh
~/cap-tools/cap-make check project.lisp
~/cap-tools/cap-make build --jobs 2 project.lisp
~/cap-tools/cap-make run --sdk ~/git/cheriot-rtos/sdk --jobs 2 project.lisp
~/cap-tools/cap-make size project.lisp
```

### `cap-opt` - LISP Optimiser
Optimises source, lowered, or assembly LISP (automatically run by `~/cap-tools/cap build --release`).

```sh
~/cap-tools/cap-opt --target rv64imac main.lisp -o main.opt.lisp
~/cap-tools/cap-opt --target rv64imac main.s.lisp -o main.s.opt.lisp
```

### `cap-prove` - Formal Verifier
Proves `:pre`/`:post`/`:total` contracts, discharges `cap-infer` `:unproven` sites (`upgrade`), erases proved overflow traps (`--erase-traps`), and validates compiled ELF `.o` machine code (`validate`).

```sh
~/cap-tools/cap-prove main.lisp --emit-proofs main.proof.lisp
~/cap-tools/cap-prove upgrade --erase-traps main.inferred.lisp -o main.proven.lisp
~/cap-tools/cap-prove validate --isa rv64imc main.lisp main.o
```

### `cap-query` - Relational Code Query & Refactoring
Queries `.facts` streams or `.lisp` ASTs (`--source`), runs structural edits, and applies diagnostic auto-fixes (`--fix`).

```sh
~/cap-tools/cap-query build.facts '(select [id tool command] {:from compilation})'
~/cap-tools/cap-query --source main.lisp '(select [id head] {:from node, :where (eq head "defn")})'
```

### `cap-riscv` - RISC-V / CHERI Simulator
Simulates RV32/RV64/RVY/CHERIoT ELF binaries and S-mode OS kernels (`--sbi`) with Sv39/Sv48/Sv57 + CHERI PTEs, PMP, UART, timers, traces, and WebSocket/socket devices.

```sh
~/cap-tools/cap-riscv --target rv64imacy_zicsr_zifencei --privileges m firmware.elf
~/cap-tools/cap-riscv --sbi --target rv64imacy_zicsr_zifencei --memory 256MiB kernel.elf
~/cap-tools/cap-riscv --dry-run --privileges mu examples/cap-riscv/asm/memory-map/main.elf
```

### `cap-riscv-bridge` - Host I/O Bridge
Connects `cap-riscv` devices to host GPIO, I2C, or SPI hardware.

```sh
~/cap-tools/cap-riscv-bridge gpio gpiochip0 --out 0=17 --channel leds
```

### `cap-test` - Test & Table Generator
Generates coverage tests, tables, runtime sources, and runs acid/bootstrap checks.

```sh
~/cap-tools/cap-test check --root . tests/cap-common/coverage.lisp tests/cap-common/generated/covers.lisp
~/cap-tools/cap-test tables .
```

---

## Demos

Run these from the CAP repository root after installing `~/cap-tools`. External OS repositories live under `~/git`:

```sh
mkdir -p ~/git
```

### 1. Live PMP Memory Map Demo (`cap-riscv`, no extra repos needed)

Runs a pre-built RV32 M+U kernel/user binary under hardware PMP protection and streams live allocations and real PMP faults to a browser grid.

```sh
# Terminal 1: start the simulator on WebSocket port 9104
~/cap-tools/cap-riscv --privileges mu \
  --device uart,at=0x10001000,io=websocket-listen:9104 \
  examples/cap-riscv/asm/memory-map/main.elf

# Terminal 2: serve the browser page
python3 -m http.server 8000 --directory examples/cap-riscv/browser
# Open http://127.0.0.1:8000/memory-map.html
```

### 2. CHERIoT RTOS Demo

Builds and runs upstream CHERIoT RTOS (`431ade08`) purely with CAP tools on `cap-riscv`.

```sh
git clone --recurse-submodules https://github.com/CHERIoT-Platform/cheriot-rtos.git ~/git/cheriot-rtos
git -C ~/git/cheriot-rtos checkout 431ade08
git -C ~/git/cheriot-rtos submodule update --init --recursive

~/cap-tools/cap make run --sdk ~/git/cheriot-rtos/sdk --jobs 2 \
  examples/cheriot-rtos/examples/hello-world/project.lisp
```

### 3. CHERI-Zephyr (RV64Y Purecap) Demo

Builds and runs CHERI-Zephyr samples and CHERI hardware fault self-tests on RV64Y purecap using `cap-make` and `cap-riscv`.

```sh
git clone --branch collab-cheri-v0.5.0 \
  https://github.com/CHERI-Alliance/CHERI-zephyr.git ~/git/cheri-zephyr
git -C ~/git/cheri-zephyr checkout 3910bda93c4215e2fea9a5941585b12f2e7fdb60
git -C ~/git/cheri-zephyr apply "$PWD/examples/zephyr/rvy-0.9.10.patch"

~/cap-tools/cap make run --sdk ~/git/cheri-zephyr --jobs 2 \
  examples/zephyr/samples/hello-world/project.lisp
~/cap-tools/cap make run --sdk ~/git/cheri-zephyr --jobs 2 \
  examples/zephyr/apps/cheri-selftest/project.lisp
```

---

## Licenses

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

---

## Research & Architecture Map

- `crates/cap-common-riscv/src/capability/{cheriot.rs,y.rs}` - CHERIoT 64-bit and RVY 128-bit compressed bounds, exponents, and representability (*CHERI Concentrate*, IEEE TC 2019; *CHERI ISA v9*; *CHERIoT*, MICRO 2023).
- `crates/cap-riscv/` - Cycle/instruction simulator with tagged memory, CHERIoT revocation shadow, and PMP (*CHERI*, ISCA 2014; *Cornucopia* / *Cornucopia Reloaded*, S&P 2020 / ASPLOS 2024).
- `tables/semantics/riscv.lisp`, `tables/riscv/`, `tables/{cheriot,rvy}.lisp` - Sail-derived declarative ISA encodings and operational semantics (*Sail*, POPL 2019).
- `crates/cap-ld/src/{cheriot.rs,firmware.rs}`, `crates/cap-lisp/src/emit/asm/compartment.rs`, `crates/cap-make/` - Sealed compartment ABI, export/import tables, and declarative firmware linking (*CHERI Compartmentalization*, S&P 2015; *CHERIoT RTOS*, SOSP 2025).
- `crates/cap-lang-cc/`, `crates/cap-lisp/src/emit/capabilities.rs` - Purecap C/C++ pointer provenance, subobject bounds, and psABI lowering (*CheriABI*, ASPLOS 2019; *CHERI C/C++ Programming Guide*; *Cerberus*, POPL 2019).
- `crates/cap-infer/`, `tables/contracts/` - Automated spatial/temporal/RAII inference, `:counted-by` bounds, and `unsafe_region` blame tracking (*Checked C*, SecDev 2018 / CSF 2022; *RefinedC*, PLDI 2021).
- `crates/cap-lisp/src/analyze/` - Ownership, mutable/shared lease checking, and `unsafe` boundary isolation (*RustBelt*, POPL 2018).
- `crates/cap-prove/`, `crates/cap-kernel/`, `crates/cap-opt/` - Proof-carrying contracts, zero-search certificate checking, and machine-code translation validation (*Proof-Carrying Code*, POPL 1997; *CompCert*, CACM 2009; *seL4 Translation Validation*, PLDI 2013).
