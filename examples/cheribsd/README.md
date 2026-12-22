# CheriBSD (RV64Y Pure-Capability) with CAP

This example demonstrates compiling both:

1. A **pure-capability RV64Y CheriBSD CheriABI userspace executable**
   (`cheriabi_hello.c`, using `--target=riscv64c-unknown-freebsd15.0` and
   FreeBSD's `t0` syscall ABI).
2. A **bootable CheriBSD RV64Y S-mode kernel ELF** (`kernel_boot.S`,
   `kernel_main.c`, `kernel.ld`) linked directly against upstream
   `CTSRD-CHERI/cheribsd` (`cheri-rv64y-0910`) kernel sources:
   - `sys/riscv/riscv/sbi.c` and `sys/riscv/include/sbi.h`
   - `sys/riscv/include/pte.h` (RV64Y Sv39+CHERI PTE bits)
   - `sys/riscv/include/cherireg.h`
   - `sys/contrib/libfdt/` (`fdt.c`, `fdt_ro.c`, `fdt_strerror.c`, ...)
   - `sys/libkern/` (`strlen.c`, `strcmp.c`, `strlcpy.c`, `memset.c`,
     `memcmp.c`, `crc16.c`, ...)

All compilation, assembly, and linking use CAP tools (`cap-compat-clang`,
`cap-as`, and `cap-compat-ld` / `cap-ld`).

## Files

- `cheriabi_hello.c`: Standalone RV64Y purecap CheriBSD CheriABI userspace
  self-test.
- `project.lisp`: `cap-make` project file for `cheriabi_hello.c`.
- `kernel_boot.S`: RV64Y S-mode SBI entry (`0x80200000`, `a0=hartid`,
  `a1=dtb_pa`).
- `kernel_main.c`: S-mode kernel entry calling upstream `sbi.c`, `libfdt`,
  `libkern`, and verifying RV64Y Sv39+CHERI PTEs and hardware capabilities.
- `kernel.ld`: S-mode linker script at `KERNEL_LMA = 0x80200000`.

## Building the CheriABI Purecap Userspace Example

```sh
mkdir -p /tmp/cap-os-build/cheribsd
~/cap-tools/cap-compat-clang --target=riscv64c-unknown-freebsd15.0 -O2 -ffreestanding \
    -nostdinc -nostdlib -mcmodel=medium -cheri-bounds=subobject-safe \
    -mcheri-cap-table-abi=pcrel -Werror=cheri-capability-misuse \
    -Wl,-e,_start --ignore-temporal --ignore-spatial \
    examples/cheribsd/cheriabi_hello.c -o /tmp/cap-os-build/cheribsd/cheriabi_hello
```

## Building the CheriBSD RV64Y S-mode Kernel ELF

Given a clean checkout of `CTSRD-CHERI/cheribsd` (`cheri-rv64y-0910`) at
`~/git/cheribsd` and out-of-tree generated headers in `$BUILD_INC` (using
`~/git/cheribsd/sys/tools/makeobjops.awk` for `bus_if.h` / `device_if.h`):

```sh
~/cap-tools/cap-compat-clang --target=riscv64c-unknown-freebsd15.0 \
    -march=rv64imacy_zicsr_zifencei -mabi=l64pc128 -mcmodel=medium \
    -ffreestanding -nostdinc -U__riscv_zcheripurecap \
    -ffunction-sections -fdata-sections \
    -D_KERNEL -DHAVE_KERNEL_OPTION_HEADERS \
    -I"$BUILD_INC" -I"$HOME/git/cheribsd/sys" -I"$HOME/git/cheribsd/sys/contrib/libfdt" \
    --ignore-temporal --ignore-spatial \
    -c ~/git/cheribsd/sys/riscv/riscv/sbi.c -o "$BUILD_OBJ/sbi.o"
```

Link `kernel_boot.o`, `kernel_main.o`, `sbi.o`, upstream `libfdt` objects, and
upstream `libkern` objects with `~/cap-tools/cap-compat-ld -T examples/cheribsd/kernel.ld --gc-sections -o /tmp/cap-os-build/cheribsd/kernel.elf`.

## Booting under `cap-riscv --sbi`

```sh
~/cap-tools/cap-riscv --sbi --target rv64imacy_zicsr_zifencei --memory 256MiB \
    /tmp/cap-os-build/cheribsd/kernel.elf
```

## Licensing

Cap-authored files in this directory are licensed under the MIT License (see
root `LICENSE`). Upstream CheriBSD sources are BSD-2-Clause.
