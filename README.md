# Compilation Analysis and Proof

CAP is a capability-aware RISC-V (RV32, RV64, RVY, CHERIoT) compiler, safety verifier, firmware builder, and simulator toolchain written in Base Rust with zero external crate dependencies.

## Core Concepts

| Term | Description |
| --- | --- |
| Cap LISP and Assembly LISP | Canonical Clojure-parseable `.lisp` and `.s.lisp` IR lowered from C, C++, Rust, and GNU assembly. `cap build` and `cap check` keep formatted `.lisp` files in `.cap-build/` (override with `--build-dir`). |
| Deterministic CLI | Core programs read no dotfiles or environment variables; the command line and named inputs define the build. |
| Facts | Relational `.facts` records (`file`, `compilation`, `origin`, `node`, `verdict`, `unsafe_region`, `policy_finding`) emitted with `--facts FILE` and queried or refactored with `cap-query`. |
| Kernel | `cap-kernel` is the small, zero-search trusted checker that independently verifies `.proof.lisp` certificates and `rv64-refines` ELF proofs so neither `cap-prove` nor the compiler has to be trusted. |
| Origins | Source-location metadata carried through parsing, lowering, and optimisation so diagnostics, facts, and emitted instructions map back to source lines. |
| Policy | `cap policy` audits contracts and trust boundaries (`P001`-`P012` plus custom `--rules FILE` rules) so proofs cannot be bypassed with vacuous `:post`, contradictory `:pre`, `(axiom ...)`, `(unsafe {:ignore ...})`, unverified `extern`/`asm`, or missing ELF proofs. |
| Proofs | `cap-prove` searches for proofs of `:pre`, `:post`, and `:total` contracts, upgrades unproven sites, erases proved overflow traps, and writes `.proof.lisp` certificates for `cap-kernel` to check. |
| Safety Inference | `cap-infer` infers RAII ownership, temporal lifetimes, and spatial pointer bounds on Cap LISP and marks remaining sites as `unsafe` regions. |
| Targets | `--target`, `--abi`, and `--environment` select RV32, RV64, CHERI RV64Y (`y`), CHERIoT (`xcheriot`), or software capabilities (`-softcaps`), driven by the data tables under `tables/`. |

## Build & Install

```sh
CARGO_BUILD_JOBS=2 cargo build --workspace --release
mkdir -p ~/cap-tools
./target/release/cap install ~/cap-tools
```

`cap install` copies each distinct binary once into `~/cap-tools` and creates relative symlinks for multi-call aliases (`cap-lang-c++`, `cap-as-riscv*`, `cap-compat-*`). Run `~/cap-tools/<tool> --help` on any binary for full options.

## Get Started

Run these from the CAP repository root after installing `~/cap-tools`. External OS repositories live under `~/git`:

```sh
mkdir -p ~/git
```

### 1. Live Memory Map Demos

Streams live heap allocations, frees, and real hardware protection faults (RV32 PMP access faults, CHERIoT 64-bit capability faults, or CHERI RV64Y 128-bit capability faults) to a browser grid.

```sh
# Terminal 1: start one of the simulators on WebSocket port 9104
# RV32 PMP:
~/cap-tools/cap-riscv --privileges mu \
  --device uart,at=0x10001000,io=websocket-listen:9104 \
  examples/cap-riscv/asm/memory-map/main.elf

# CHERIoT (64-bit hardware capabilities: bounds, tag, and permission faults):
~/cap-tools/cap-riscv --target rv32emc_xcheriot \
  --device uart,at=0x10001000,io=websocket-listen:9104 \
  examples/cap-riscv/asm/memory-map-cheriot/main.elf

# CHERI RV64Y (128-bit hardware capabilities: bounds, tag, and permission faults):
~/cap-tools/cap-riscv --target rv64imacy_zicsr_zifencei \
  --device uart,at=0x10001000,io=websocket-listen:9104 \
  examples/cap-riscv/asm/memory-map-cheri/main.elf

# Terminal 2: serve the browser page
python3 -m http.server 8000 --directory examples/cap-riscv/browser
# Open http://127.0.0.1:8000/memory-map.html
```

### 2. CHERIoT RTOS & CHERIoT Rust Demos

Builds and runs upstream CHERIoT RTOS and a mixed Base Rust + C++ CHERIoT compartment (`hello-rust`) with CAP on `cap-riscv`.

```sh
git clone --recurse-submodules https://github.com/CHERIoT-Platform/cheriot-rtos.git ~/git/cheriot-rtos

~/cap-tools/cap make run --sdk ~/git/cheriot-rtos/sdk --jobs 2 \
  examples/cheriot-rtos/examples/hello-world/project.lisp

~/cap-tools/cap make run --sdk ~/git/cheriot-rtos/sdk --jobs 2 \
  examples/cheriot-rtos/examples/hello-rust/project.lisp
```

### 3. CHERIoT RTOS Network Stack Demo

Builds and boots the 28-compartment CHERIoT RTOS network stack (`DNS`, `Firewall`, `NetAPI`, `TCPIP`, `SNTP`, `wall_clock`, `randombytes`) from upstream `CHERIoT-Platform/network-stack` on `cap-riscv` (requires `~/git/cheriot-rtos` from Demo 2).

```sh
git clone --recurse-submodules https://github.com/CHERIoT-Platform/network-stack.git ~/git/network-stack

~/cap-tools/cap make run --sdk ~/git/cheriot-rtos/sdk --jobs 2 \
  examples/cheriot-network-stack/examples/01.SNTP/project.lisp
```

### 4. CHERI-Zephyr Demo

Builds and runs CHERI-Zephyr samples and CHERI hardware fault self-tests on RV64Y purecap using `cap-make` and `cap-riscv`.

```sh
git clone --branch collab-cheri-v0.5.0 \
  https://github.com/CHERI-Alliance/CHERI-zephyr.git ~/git/cheri-zephyr
git -C ~/git/cheri-zephyr apply "$PWD/examples/zephyr/rvy-0.9.10.patch"

~/cap-tools/cap make run --sdk ~/git/cheri-zephyr --jobs 2 \
  examples/zephyr/samples/hello-world/project.lisp
~/cap-tools/cap make run --sdk ~/git/cheri-zephyr --jobs 2 \
  examples/zephyr/apps/cheri-selftest/project.lisp
```

### 5. CHERI-Linux Demo

Builds a standalone purecap RV64Y `/init` self-test and the Linux 7.1 kernel (`CHERI-Alliance/linux`) with CAP tools and boots directly in `cap-riscv --sbi` (no external OpenSBI blob required).

```sh
git clone --depth 1 --branch codasip-cheri-riscv-7.1 \
  https://github.com/CHERI-Alliance/linux.git ~/git/linux

# Build the purecap RV64Y /init and pack initramfs.cpio
mkdir -p /tmp/cap-os-build/cheri-linux/rootfs
~/cap-tools/cap-compat-gcc -march=rv64imacy -mabi=l64pc128 -O2 \
  -ffreestanding -nostdinc -nostdlib -Wl,-e,_start \
  --ignore-temporal --ignore-spatial \
  examples/cheri-linux/init.c -o /tmp/cap-os-build/cheri-linux/init
cp /tmp/cap-os-build/cheri-linux/init /tmp/cap-os-build/cheri-linux/rootfs/init
chmod +x /tmp/cap-os-build/cheri-linux/rootfs/init
find /tmp/cap-os-build/cheri-linux/rootfs -maxdepth 1 -printf '%P\n' \
  | grep -v '^$' \
  | cpio -D /tmp/cap-os-build/cheri-linux/rootfs -o -H newc \
  > /tmp/cap-os-build/cheri-linux/initramfs.cpio

# Configure and build Linux 7.1 out-of-tree with CAP
mkdir -p /tmp/cap-os-build/cheri-linux/build
make -C ~/git/linux O=/tmp/cap-os-build/cheri-linux/build \
  ARCH=riscv CROSS_COMPILE=riscv-none-elf- \
  CC="$HOME/cap-tools/cap-compat-gcc --ignore-temporal --ignore-spatial" \
  LD="$HOME/cap-tools/cap-compat-ld" AR="$HOME/cap-tools/cap-compat-ar" \
  NM="$HOME/cap-tools/cap-compat-nm" OBJCOPY="$HOME/cap-tools/cap-compat-objcopy" \
  tinyconfig
printf '%s\n' CONFIG_MMU=y CONFIG_PRINTK=y CONFIG_TTY=y \
  CONFIG_SERIAL_EARLYCON=y CONFIG_SERIAL_EARLYCON_RISCV_SBI=y \
  CONFIG_RISCV_SBI_V01=y CONFIG_SERIAL_8250=y CONFIG_SERIAL_8250_CONSOLE=y \
  CONFIG_BLK_DEV_INITRD=y CONFIG_BINFMT_ELF=y \
  >> /tmp/cap-os-build/cheri-linux/build/.config
make -C ~/git/linux O=/tmp/cap-os-build/cheri-linux/build \
  ARCH=riscv CROSS_COMPILE=riscv-none-elf- \
  CC="$HOME/cap-tools/cap-compat-gcc --ignore-temporal --ignore-spatial" \
  olddefconfig
make -C ~/git/linux O=/tmp/cap-os-build/cheri-linux/build -j2 \
  ARCH=riscv CROSS_COMPILE=riscv-none-elf- \
  CC="$HOME/cap-tools/cap-compat-gcc --ignore-temporal --ignore-spatial" \
  Image

# Boot the kernel in cap-riscv with built-in SBI v2.0 and FDT v17
~/cap-tools/cap-riscv --sbi --target rv64imac_zicsr_zifencei --memory 256MiB \
  --cmdline "earlycon=sbi console=ttyS0" \
  --initrd /tmp/cap-os-build/cheri-linux/initramfs.cpio \
  /tmp/cap-os-build/cheri-linux/build/arch/riscv/boot/Image
```

### 6. CheriBSD Demo

Builds both a standalone RV64Y purecap CheriBSD CheriABI userspace binary (`cheriabi_hello`) and a bootable CheriBSD RV64Y S-mode kernel ELF linked against upstream `CTSRD-CHERI/cheribsd` (`sbi.c`, `libfdt`, `libkern`), then boots it in `cap-riscv --sbi`.

```sh
git clone --depth 1 --branch cheri-rv64y-0910 \
  https://github.com/CTSRD-CHERI/cheribsd.git ~/git/cheribsd

OUT=/tmp/cap-os-build/cheribsd
BUILD=$OUT/kern-build
SYS=~/git/cheribsd/sys
mkdir -p "$BUILD/inc" "$BUILD/obj"

# Build the standalone RV64Y purecap CheriABI userspace self-test
~/cap-tools/cap-compat-clang --target=riscv64c-unknown-freebsd15.0 -O2 \
  -ffreestanding -nostdinc -nostdlib -mcmodel=medium \
  -cheri-bounds=subobject-safe -mcheri-cap-table-abi=pcrel \
  -Werror=cheri-capability-misuse -Wl,-e,_start \
  --ignore-temporal --ignore-spatial \
  examples/cheribsd/cheriabi_hello.c -o "$OUT/cheriabi_hello"

# Generate FreeBSD kernel interface headers out-of-tree
ln -sfn "$SYS/riscv/include" "$BUILD/inc/machine"
for h in opt_ddb.h opt_kstack_pages.h opt_platform.h opt_pmap.h opt_sched.h \
         opt_watchdog.h opt_global.h opt_vm.h opt_capsicum.h opt_compat.h \
         opt_cheri.h opt_ktrace.h opt_stack.h opt_printf.h opt_config.h \
         opt_hwpmc_hooks.h opt_inet.h opt_inet6.h; do
  : > "$BUILD/inc/$h"
done
printf 'struct thread_lite { int td_pinned; };\n' > "$BUILD/inc/offset.inc"
(cd "$BUILD/inc" \
  && awk -f "$SYS/tools/makeobjops.awk" "$SYS/kern/bus_if.m" -h \
  && awk -f "$SYS/tools/makeobjops.awk" "$SYS/kern/device_if.m" -h \
  && awk -f "$SYS/tools/makeobjops.awk" "$SYS/kern/linker_if.m" -h \
  && awk -f "$SYS/tools/makeobjops.awk" "$SYS/dev/ofw/ofw_bus_if.m" -h \
  && awk -f "$SYS/tools/makeobjops.awk" "$SYS/kern/pic_if.m" -h \
  && awk -f "$SYS/tools/makeobjops.awk" "$SYS/libkern/iconv_converter_if.m" -h)

# Assemble S-mode boot entry and compile kernel_main + upstream CheriBSD sources
~/cap-tools/cap-as --gnu --target rv64imacy_zicsr_zifencei --abi lp64 \
  --allow-draft y=0.9.10 -o "$BUILD/obj/kernel_boot.o" examples/cheribsd/kernel_boot.S

CFLAGS="--target=riscv64c-unknown-freebsd15.0 -march=rv64imacy_zicsr_zifencei \
  -mabi=l64pc128 -mcmodel=medium -O2 -ffreestanding -nostdinc \
  -ffunction-sections -fdata-sections -U__riscv_zcheripurecap \
  -D_KERNEL -DHAVE_KERNEL_OPTION_HEADERS \
  -I$BUILD/inc -I$SYS -I$SYS/contrib/libfdt -I$SYS/contrib/ck/include \
  --ignore-temporal --ignore-spatial"

~/cap-tools/cap-compat-clang $CFLAGS -c examples/cheribsd/kernel_main.c \
  -o "$BUILD/obj/kernel_main.o"
for src in \
  "$SYS/riscv/riscv/sbi.c" "$SYS/riscv/riscv/cache.c" "$SYS/riscv/riscv/clock.c" \
  "$SYS/contrib/libfdt/fdt.c" "$SYS/contrib/libfdt/fdt_strerror.c" \
  "$SYS/libkern/strcmp.c" "$SYS/libkern/strncmp.c" "$SYS/libkern/strlcpy.c" \
  "$SYS/libkern/memset.c" "$SYS/libkern/memcmp.c" "$SYS/libkern/memchr.c" \
  "$SYS/libkern/strchr.c" "$SYS/libkern/strnlen.c" "$SYS/libkern/bcopy.c" \
  "$SYS/libkern/crc16.c"; do
  ~/cap-tools/cap-compat-clang $CFLAGS -c "$src" \
    -o "$BUILD/obj/$(basename "$src" .c).o"
done

~/cap-tools/cap-compat-ld -T examples/cheribsd/kernel.ld --gc-sections \
  -o "$OUT/kernel.elf" "$BUILD/obj/"*.o

# Boot the RV64Y purecap kernel in cap-riscv with built-in SBI v2.0
~/cap-tools/cap-riscv --sbi --target rv64imacy_zicsr_zifencei --memory 256MiB \
  "$OUT/kernel.elf"
```

## Binaries & Common Examples

### `cap`
Drives mixed-language builds, checks, conversions, formatting, linting, policy verification, diagnostics, and forwards `cap <name>` to `cap-<name>`. Intermediate LISP files from `build`/`check` are kept in `.cap-build/` (override with `--build-dir DIR`).

```sh
~/cap-tools/cap build main.c util.rs --target rv64imac --abi lp64 -o prog
~/cap-tools/cap build --release --build-dir out-lisp main.c -o prog
~/cap-tools/cap check main.c util.rs
~/cap-tools/cap convert --to lisp main.c -o main.lisp
~/cap-tools/cap convert --to c util.rs -o util.c
~/cap-tools/cap fmt main.lisp
~/cap-tools/cap fmt --pretty --clojure main.lisp
~/cap-tools/cap lint main.lisp
~/cap-tools/cap policy main.lisp main.proof.lisp
~/cap-tools/cap policy --strict --rules rules.lisp project.lisp
~/cap-tools/cap policy --facts policy.facts main.lisp
~/cap-tools/cap explain L002
~/cap-tools/cap targets
~/cap-tools/cap install ~/cap-tools
```

### `cap-as`
Assembles Cap Assembly LISP (or GNU assembly with `--gnu`) into ELF objects, or disassembles objects back to assembly LISP (aliases: `cap-as-riscv`, `cap-as-riscv-y`, `cap-as-riscv-cheriot`).

```sh
~/cap-tools/cap-as --target rv64imac main.s.lisp -o main.o
~/cap-tools/cap-as --gnu --target rv64imac start.S -o start.o
~/cap-tools/cap-as --disassemble main.o -o main.dis.s.lisp
```

### `cap-compat`
Multi-call driver emulating `gcc`, `cc`, `g++`, `c++`, `clang`, `clang++`, `as`, `ld`, `ld.bfd`, `ld.lld`, `ar`, `llvm-ar`, `ranlib`, `llvm-ranlib`, `nm`, `llvm-nm`, `objcopy`, `llvm-objcopy`, `rustc`, and `cargo` (also runnable as `~/cap-tools/cap-compat <tool> ...`).

```sh
~/cap-tools/cap-compat-gcc -c main.c -o main.o
~/cap-tools/cap-compat-clang++ -c app.cc -o app.o
~/cap-tools/cap-compat-ar rcs libfoo.a main.o
~/cap-tools/cap-compat-cargo build
```

### `cap-infer`
Infers RAII ownership, temporal lifetimes, and spatial pointer bounds over checked Cap LISP.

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
Imports GNU RISC-V / RVY / CHERIoT assembly (`.s`/`.S`) into Cap Assembly LISP and exports back to GNU assembly.

```sh
~/cap-tools/cap-lang-asm import start.S -o start.s.lisp
~/cap-tools/cap-lang-asm export start.s.lisp -o start.out.s
```

### `cap-lang-cc` / `cap-lang-c++`
Imports C or C++23 into Cap LISP (with automatic safety inference) and exports Cap LISP back to C or C++. Invoked as `cap-lang-c++` (or with `--language c++`) for C++.

```sh
~/cap-tools/cap-lang-cc import main.c -o main.lisp
~/cap-tools/cap-lang-c++ import app.cc -o app.lisp
~/cap-tools/cap-lang-cc export main.lisp -o main.out.c
~/cap-tools/cap-lang-c++ export app.lisp -o app.out.cc
```

### `cap-lang-rustc`
Imports Base Rust (2021/2024) into Cap LISP and exports Cap LISP back to Rust.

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
Type-checks, lease-checks, lowers, and emits assembly LISP (`.s.lisp`) from Cap LISP (`.lisp`).

```sh
~/cap-tools/cap-lisp check --target rv64imac main.lisp -o main.checked.lisp
~/cap-tools/cap-lisp --target rv64imac main.lisp -o main.s.lisp
```

### `cap-make`
Builds and runs CHERIoT RTOS and CHERI-Zephyr firmware directly from Cap LISP project files (no CMake/Ninja/linker scripts). Also available as `~/cap-tools/cap make`.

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

### `cap-riscv`
Simulates RV32/RV64/RVY/CHERIoT ELF binaries and S-mode OS kernels (`--sbi`) with Sv39/Sv48/Sv57 + CHERI PTEs, PMP, UART, timers, traces, and WebSocket/socket devices.

```sh
~/cap-tools/cap-riscv --target rv64imacy_zicsr_zifencei --privileges m firmware.elf
~/cap-tools/cap-riscv --sbi --target rv64imacy_zicsr_zifencei --memory 256MiB kernel.elf
~/cap-tools/cap-riscv --dry-run --privileges mu examples/cap-riscv/asm/memory-map/main.elf
```

### `cap-riscv-bridge`
Connects `cap-riscv` devices to host GPIO, I2C, or SPI hardware.

```sh
~/cap-tools/cap-riscv-bridge gpio gpiochip0 --out 0=17 --channel leds
```

### `cap-test`
Generates coverage tests, tables, runtime sources, and runs acid/bootstrap checks.

```sh
~/cap-tools/cap-test check --root . tests/cap-common/coverage.lisp tests/cap-common/generated/covers.lisp
~/cap-tools/cap-test tables .
```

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

## Papers & Source Map

- `crates/cap-common-riscv/src/capability/{cheriot.rs,y.rs}` - CHERIoT 64-bit and RVY 128-bit compressed bounds, exponents, and representability (*CHERI Concentrate*, IEEE TC 2019; *CHERI ISA v9*; *CHERIoT*, MICRO 2023).
- `crates/cap-riscv/` - Cycle/instruction simulator with tagged memory, CHERIoT revocation shadow, and PMP (*CHERI*, ISCA 2014; *Cornucopia* / *Cornucopia Reloaded*, S&P 2020 / ASPLOS 2024).
- `tables/semantics/riscv.lisp`, `tables/riscv/`, `tables/{cheriot,rvy}.lisp` - Sail-derived declarative ISA encodings and operational semantics (*Sail*, POPL 2019).
- `crates/cap-ld/src/{cheriot.rs,firmware.rs}`, `crates/cap-lisp/src/emit/asm/compartment.rs`, `crates/cap-make/` - Sealed compartment ABI, export/import tables, and declarative firmware linking (*CHERI Compartmentalization*, S&P 2015; *CHERIoT RTOS*, SOSP 2025).
- `crates/cap-lang-cc/`, `crates/cap-lisp/src/emit/capabilities.rs` - Purecap C/C++ pointer provenance, subobject bounds, and psABI lowering (*CheriABI*, ASPLOS 2019; *CHERI C/C++ Programming Guide*; *Cerberus*, POPL 2019).
- `crates/cap-infer/`, `tables/contracts/` - Automated spatial/temporal/RAII inference, `:counted-by` bounds, and `unsafe_region` blame tracking (*Checked C*, SecDev 2018 / CSF 2022; *RefinedC*, PLDI 2021).
- `crates/cap-lisp/src/analyze/` - Ownership, mutable/shared lease checking, and `unsafe` boundary isolation (*RustBelt*, POPL 2018).
- `crates/cap-prove/`, `crates/cap-kernel/`, `crates/cap-opt/` - Proof-carrying contracts, zero-search certificate checking, and machine-code translation validation (*Proof-Carrying Code*, POPL 1997; *CompCert*, CACM 2009; *seL4 Translation Validation*, PLDI 2013).
