# CHERI-Linux (RISC-V 64 / RV64Y) with CAP

This example demonstrates building:

1. **Linux 7.1 (`CHERI-Alliance/linux`)** out-of-tree for RISC-V 64 using
   `cap-compat-gcc` (`--ignore-temporal --ignore-spatial`), including both
   plain RV64 (`lp64`) and CHERI (`CONFIG_RISCV_CHERI=y`) configuration probes.
2. A **standalone pure-capability RV64Y (`rv64imacy`, `l64pc128`) Linux `/init`**
   executable (`init.c`) that verifies hardware CHERI capability tags, bounds
   narrowing, permission attenuation, and tag clearing, packaged into a `newc`
   `initramfs.cpio`.

## Files

- `init.c`: Freestanding purecap RV64Y Linux userspace `/init` self-test.
- `project.lisp`: `cap-make` project definition for `init.c`.

## Building the Purecap RV64Y `/init` and `initramfs.cpio`

Using `~/cap-tools/cap-compat-gcc`:

```sh
mkdir -p /tmp/cap-os-build/cheri-linux/rootfs
~/cap-tools/cap-compat-gcc -march=rv64imacy -mabi=l64pc128 -O2 -ffreestanding -nostdlib \
    -Wl,-e,_start --ignore-temporal --ignore-spatial \
    examples/cheri-linux/init.c -o /tmp/cap-os-build/cheri-linux/init

cp /tmp/cap-os-build/cheri-linux/init /tmp/cap-os-build/cheri-linux/rootfs/init
chmod +x /tmp/cap-os-build/cheri-linux/rootfs/init
cd /tmp/cap-os-build/cheri-linux/rootfs
printf 'init\n' | cpio -o -H newc > /tmp/cap-os-build/cheri-linux/initramfs.cpio
```

## Building Linux 7.1 Out-of-Tree with CAP

Given a clean checkout of `CHERI-Alliance/linux` (branch
`codasip-cheri-riscv-7.1`) at `~/git/linux`:

```sh
mkdir -p /tmp/cap-os-build/cheri-linux/build-rv64
make -C ~/git/linux O=/tmp/cap-os-build/cheri-linux/build-rv64 \
    ARCH=riscv CROSS_COMPILE=riscv-none-elf- \
    CC="$HOME/cap-tools/cap-compat-gcc --ignore-temporal --ignore-spatial" \
    LD="$HOME/cap-tools/cap-compat-ld" AR="$HOME/cap-tools/cap-compat-ar" \
    NM="$HOME/cap-tools/cap-compat-nm" OBJCOPY="$HOME/cap-tools/cap-compat-objcopy" \
    tinyconfig

cat >> /tmp/cap-os-build/cheri-linux/build-rv64/.config <<'EOF'
CONFIG_MMU=y
CONFIG_PRINTK=y
CONFIG_TTY=y
CONFIG_SERIAL_EARLYCON=y
CONFIG_SERIAL_EARLYCON_RISCV_SBI=y
CONFIG_RISCV_SBI_V01=y
CONFIG_SERIAL_8250=y
CONFIG_SERIAL_8250_CONSOLE=y
CONFIG_BLK_DEV_INITRD=y
CONFIG_BINFMT_ELF=y
EOF

make -C ~/git/linux O=/tmp/cap-os-build/cheri-linux/build-rv64 \
    ARCH=riscv CROSS_COMPILE=riscv-none-elf- \
    CC="$HOME/cap-tools/cap-compat-gcc --ignore-temporal --ignore-spatial" \
    LD="$HOME/cap-tools/cap-compat-ld" AR="$HOME/cap-tools/cap-compat-ar" \
    NM="$HOME/cap-tools/cap-compat-nm" OBJCOPY="$HOME/cap-tools/cap-compat-objcopy" \
    olddefconfig
```

Then build `Image` (and `vmlinux`) with CAP compiling all C translation units
and GNU binutils assembling `.S` and linking `vmlinux`.

## Booting under `cap-riscv --sbi`

```sh
~/cap-tools/cap-riscv --sbi --target rv64imac_zicsr_zifencei --memory 256MiB \
    --initrd /tmp/cap-os-build/cheri-linux/initramfs.cpio \
    --cmdline "earlycon=sbi console=ttyS0" \
    /tmp/cap-os-build/cheri-linux/Image
```

## Licensing

Files in this directory are licensed under the MIT License (see root `LICENSE`).
