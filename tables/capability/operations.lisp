;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(permissions rvy
  {:load 0x40000, :store 0x1, :execute 0x20000, :load-cap 0x20, :store-cap 0x20,
    :load-mutable 0x2, :system 0x10000})
(permissions cheriot
  {:load 0x20, :store 0x4, :execute 0x100, :load-cap 0x40, :store-cap 0x40,
    :load-mutable 0x8, :system 0x80, :global 0x1, :load-global 0x2,
    :store-local 0x10, :seal 0x400, :unseal 0x200, :user0 0x800})
(policy rvy {:rodata-cap-relocs :forbidden})
(policy cheriot {:rodata-cap-relocs :loader})

(operation cap-address [cap] ptraddr
  {:rvy integer, :cheriot cgetaddr, :soft address, :none address})
(operation cap-with-address [cap int] same
  {:rvy yaddrw, :cheriot csetaddr, :soft address, :none address})
(operation cap-add [cap int] same
  {:rvy [yadd yaddi], :cheriot [cincaddr cincaddrimm], :soft address, :none address})
(operation cap-base [cap] ptraddr {:rvy ybaser, :cheriot cgetbase, :soft descriptor, :none []})
(operation cap-length [cap] usize {:rvy ylenr, :cheriot cgetlen, :soft descriptor, :none []})
(operation cap-top [cap] ptraddr {:rvy ytopr, :cheriot cgettop, :soft descriptor, :none []})
(operation cap-valid? [cap] bool {:rvy ytagr, :cheriot cgettag, :soft descriptor, :none []})
(operation cap-perms [cap] usize {:rvy ypermr, :cheriot cgetperm, :soft descriptor, :none []})
(operation cap-restrict [cap perms] same
  {:rvy ypermc, :cheriot candperm, :soft helper, :none []})
(operation cap-narrow [cap int] same
  {:rvy [ybndsw ybndswi], :cheriot csetboundsexact, :soft helper, :none []})
(operation cap-narrow-round [cap int] same
  {:rvy ybndsrw, :cheriot [csetbounds csetboundsimm], :soft helper, :none []})
(operation representable-mask [int] usize
  {:rvy yamask, :cheriot cram, :soft computed, :none []})
(operation representable-length [int] usize
  {:rvy computed, :cheriot crrl, :soft computed, :none []})
(operation cap-equal-exact [cap cap] bool {:rvy yeq, :cheriot cseqx, :soft helper, :none []})
(operation cap-subset? [cap cap] bool {:rvy yss, :cheriot ctestsubset, :soft helper, :none []})
(operation cap-type [cap] usize {:rvy ytyper, :cheriot cgettype, :soft helper, :none []})
(operation cap-seal-entry [cap] sealed {:rvy yseale, :cheriot [], :soft helper, :none []})
(operation cap-seal [cap cap] sealed {:rvy [], :cheriot cseal, :soft helper, :none []})
(operation cap-unseal [sealed cap] unsealed
  {:rvy yunseals, :cheriot cunseal, :soft helper, :none []})
(operation cap-build [cap cap] same {:rvy ybld, :cheriot [], :soft [], :none []})
(operation cap-load [cap] loaded {:rvy ly, :cheriot lc, :soft checked, :none plain})
(operation cap-store [cap cap] unit {:rvy sy, :cheriot sc, :soft checked, :none plain})
(operation cap-move [cap] same {:rvy ymv, :cheriot cmove, :soft address, :none address})
(operation cap-clear-tag [cap] same {:rvy computed, :cheriot ccleartag, :soft [], :none []})
(operation cap-and-perms [cap int] same {:rvy computed, :cheriot candperm, :soft [], :none []})
(operation cap-pcc [] bytes {:rvy computed, :cheriot auipcc, :soft [], :none []})
(operation cap-csp [] bytes {:rvy ymv, :cheriot cmove, :soft [], :none []})

(operation cap-derive [cap int int privileged] same
  {:rvy computed, :cheriot computed, :soft computed, :none []})
(operation container-of [pointer type name] container
  {:rvy computed, :cheriot computed, :soft computed, :none computed})
(operation cap-low-bits [cap] usize
  {:rvy computed, :cheriot computed, :soft computed, :none computed})

(operation cap-sentry-kind [cap] usize {:rvy [], :cheriot cgettype, :soft helper, :none []})
(operation cap-global? [cap] bool {:rvy [], :cheriot computed, :soft descriptor, :none []})
(operation cap-store-local? [cap] bool {:rvy [], :cheriot computed, :soft descriptor, :none []})
(operation cap-revoked? [cap] bool {:rvy [], :cheriot computed, :soft helper, :none []})
(operation cap-mode [cap] usize {:rvy ymoder, :cheriot [], :soft descriptor, :none []})
(operation cap-set-mode [cap int] same {:rvy ymodew, :cheriot [], :soft helper, :none []})
(operation cap-seal-cond [cap cap] sealed {:rvy [], :cheriot cseal, :soft helper, :none []})
(operation cap-ddc [] bytes {:rvy computed, :cheriot [], :soft [], :none []})
(operation cap-high-bits [cap] usize {:rvy yhir, :cheriot cgethigh, :soft descriptor, :none []})
(operation cap-set-high-bits [cap int] same
  {:rvy yhiw, :cheriot csethigh, :soft helper, :none []})
