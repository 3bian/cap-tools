# CHERI-Zephyr for `cap-make` (Wholesale Cap LISP Build)

Pure `cap-make` + Cap LISP build definitions for `CHERI-Alliance/CHERI-zephyr`
(pinned commit `3910bda93c4215e2fea9a5941585b12f2e7fdb60`, with `rvy-0.9.10.patch`
applied), targeting RV64Y `0.9.10-draft` purecap (`rv64imacy_zicsr_zifencei`) on
`cap-riscv`.

**Zero external build tools:** no CMake, no Ninja, no Python (`kconfiglib`,
`edtlib`, `pyelftools`), no `dtc`, no `gperf`, and no GNU linker scripts.
`cap-make` natively generates:
- `autoconf.h` from `:kconfig`
- `devicetree_generated.h` from board `:dts` (Cap LISP devicetree)
- `version.h` from `:version`
- `strerror_table.h` from `{sdk}/lib/libc/minimal/include/errno.h`
- `syscalls/*.h`, `syscall_list.h`, `kobj-types-enum.h`, `driver-validation.h`
  from `:syscall-headers`
- `offsets.h` from compiled `offsets.o` (`SHN_ABS` ELF symbols)
- `isr_tables.s.lisp` from assembled `.intList` sections
- Native `cap-ld` layout flags from `:link`

## Layout (copy-in ready)

- `zephyr.lisp`: shared `(sdk zephyr ...)` entry point (`:path "../../../git/cheri-zephyr"`).
- `workspace.lisp`: wholesale `(workspace zephyr ...)` covering all projects.
- `boards/cap_rv64y.lisp`: RV64Y board, `:kconfig`, `:run`, and full Cap LISP `:dts`.
- `sdk/core.lisp`: Zephyr arch, drivers, kernel, OS libs, and minimal libc.
- `include/`: freestanding Cap headers (`cheri_init_globals_bw.h`, `float.h`, `stdarg.h`, `stddef.h`).
- `samples/hello-world/project.lisp`: Zephyr `samples/hello_world`.
- `samples/synchronization/project.lisp`: Zephyr `samples/synchronization`.
- `apps/cheri-selftest/project.lisp`: CHERI purecap + multithreading + heap + trap self-test.

## Usage

### From the CAP repository root (with `~/git/cheri-zephyr`)

```sh
~/cap-tools/cap make check --sdk ~/git/cheri-zephyr examples/zephyr/workspace.lisp
~/cap-tools/cap make build --sdk ~/git/cheri-zephyr --jobs 2 examples/zephyr/workspace.lisp
~/cap-tools/cap make run --sdk ~/git/cheri-zephyr --jobs 2 examples/zephyr/samples/hello-world/project.lisp
~/cap-tools/cap make run --sdk ~/git/cheri-zephyr --jobs 2 examples/zephyr/apps/cheri-selftest/project.lisp
```

## Licensing & Attribution

Cap-authored files in this directory are licensed under the MIT License (see
root `LICENSE`). `rvy-0.9.10.patch` is a modified derivative patch against
`CHERI-Alliance/CHERI-zephyr` (Apache License 2.0); full upstream copyright
notices, modification summary, and the Apache-2.0 license text are provided in
root `THIRD_PARTY_NOTICES.md`.
