// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#ifndef CHERIBSD_FS_SHELL_H
#define CHERIBSD_FS_SHELL_H

#include <sys/types.h>

int cpio_mount_initrd(const void *root_cap, uint64_t start, uint64_t end);
int cheribsd_run_selftest_fs_and_net(void);
void cheribsd_run_shell(const void *root_cap);

#endif
