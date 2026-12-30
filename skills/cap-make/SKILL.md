---
name: cap-make
description: Author and build declarative Cap LISP project.lisp manifests for CHERIoT RTOS, CHERI-Zephyr, CheriBSD, and standalone RISC-V/RV64Y images using cap-make and cap-compat.
---

# Cap Build System Skill (`cap-make` and `cap-compat`)

Use this skill when creating or maintaining `project.lisp` manifests for `cap make`, integrating upstream OS SDKs, inspecting build plans and firmware sizes, or driving Kbuild/autotools builds with `cap-compat`.

## Core `cap-make` Commands

```bash
cap make check    --sdk /path/to/sdk project.lisp            # validate manifest without compiling
cap make plan     --sdk /path/to/sdk project.lisp            # inspect resolved build graph
cap make build    --sdk /path/to/sdk --jobs 4 project.lisp   # build firmware/ELF + .build.lisp
cap make run      --sdk /path/to/sdk --jobs 4 project.lisp   # build and execute in cap-riscv
cap make audit    --sdk /path/to/sdk --strict project.lisp   # build + Stage 5 cap-infer + cap-policy
cap make size     --sdk /path/to/sdk project.lisp            # report compartment/image sizes
cap make clean    project.lisp                               # remove build outputs
```

### Useful Build Options

- `--build-dir DIR` / `--output-dir DIR`: keep builds strictly out-of-tree so upstream SDK checkouts stay clean.
- `--cache-dir DIR`: opt-in content-addressed cache across rebuilds (`--no-cache` forces a clean rebuild).
- `--emit-lisp` / `--emit-lisp-dir DIR` / `--emit-lisp-stage source|opt|lowered|asm-opt|all`: inspect intermediate Cap LISP artifacts without assembling or linking.
- `--overlay FILE`: layer environment or feature overrides onto `project.lisp` (repeatable).
- `--help-forms`: print the complete schema of supported `project.lisp` forms.

## Declarative `project.lisp` Structure

```lisp
(project my-firmware
  {:include ["sdk/base.lisp"]
   :mode :release})

(compartment app
  {:sources ["src/main.cc" "src/helper.rs"]
   :include ["include"]
   :defines ["CHERIOT_NO_AMBIENT_MALLOC"]
   :ignore [:spatial :temporal]})

(firmware my_image
  {:compartments [app]
   :libraries [freestanding debug]
   :threads [{:name "main"
              :compartment app
              :entry "entry"
              :stack-size 2048
              :trusted-stack-frames 4}]})
```

### Key Manifest Rules

1. **Target and output keys belong on `sdk`, `project`, or `firmware`:** Never place `:target` on `(compartment ...)` (fails with `B003: unknown key: :target`); set `:target` and `:output` on `(sdk ...)`, `(project ...)`, or `(firmware ...)`.
2. **Explicit thread budgets:** Always set `:stack-size` (at least `1024`) and `:trusted-stack-frames` (at least `2`) on CHERIoT threads.
3. **Least authority (`P010`):** Pass `-DCHERIOT_NO_AMBIENT_MALLOC` unless a compartment genuinely allocates, and grant `:mmio` / `:devices` only to driver compartments.
4. **Never mutate upstream SDK checkouts:** Keep `--build-dir` outside the SDK tree; `cap-make` builds strictly out-of-tree.
5. **Native link layouts:** Use `:link {...}` in `sdk` or `firmware` forms instead of raw GNU linker scripts when targeting bare-metal ELF images (`:output :elf`, `:firmware`, `:shared`, `:dynamic`, `:archive`).

## Driving External Make/Kbuild/Autotools Projects with `cap-compat`

When an upstream tree (such as Linux Kbuild, musl, or GNU autotools) expects GCC/binutils names:

```bash
# Linux Kbuild example
make -C /path/to/cheri-linux O=/tmp/build \
  ARCH=riscv CROSS_COMPILE=/path/to/cap-tools/cap-compat- \
  KCFLAGS="--ignore-temporal --ignore-spatial" Image

# Autotools / sysroot wrapper pattern
CC="cap-compat-gcc --sysroot=$SYSROOT --target=riscv64-unknown-linux-musl \
    -march=rv64imafdcy_zicsr_zifencei -mabi=l64pc128d -mcmodel=medany \
    -fwrapv --ignore-temporal --ignore-spatial --no-lisp -static"
AR="cap-compat-ar"
RANLIB="cap-compat-ranlib"
LD="cap-compat-ld"
```

- Always set `AR`, `RANLIB`, `LD`, `NM`, `OBJCOPY`, `OBJDUMP`, `READELF`, and `STRIP` to `cap-compat-*` so host binutils are never mixed into target builds.
- When an upstream `configure` script's `config.sub` rejects a custom `riscv64y` host triple, pass `--host=riscv64-unknown-linux-musl` while keeping `CC` pointed at your `cap-compat-gcc` RV64Y purecap wrapper.
- Remember that core CAP binaries read no dotfiles or hidden environment variables; pass `--sdk`, `--target`, `--abi`, and `--sysroot` explicitly on the command line.
