;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(profile rvi20u32 rv32 [i])
(profile rvi20u64 rv64 [i])
(profile rva20u64 rv64
  [i m a f d c zicsr zicntr ziccif ziccrse ziccamoa za128rs zicclsm])
(profile rva22u64 rv64
  [i m a f d c zicsr zicntr zihpm ziccif ziccrse ziccamoa zicclsm za64rs
    zihintpause zba zbb zbs zic64b zicbom zicbop zicboz zfhmin zkt])
(profile rva23u64 rv64
  [i m a f d c v zicsr zicntr zihpm ziccif ziccrse ziccamoa zicclsm za64rs
    zihintpause zba zbb zbs zic64b zicbom zicbop zicboz zfhmin zkt
    zvfhmin zvbb zvkt zihintntl zicond zimop zcmop zcb zfa zawrs supm])
(profile rvb23u64 rv64
  [i m a f d c zicsr zicntr zihpm ziccif ziccrse ziccamoa zicclsm za64rs
    zihintpause zba zbb zbs zic64b zicbom zicbop zicboz zkt zihintntl zicond
    zimop zcmop zcb zfa zawrs])
;; Pinned RISC-V Y capability profiles (OPT-017, Evidence Boundary 1; RV64Y only in CAP)
(profile rv64y rv64
  [i m a f d c zicsr zifencei zba y])
(profile rv64lya rv64
  [i m a f d c zicsr zifencei zicntr zihpm zba zbb zbs zicbom zicboz zkt y])
