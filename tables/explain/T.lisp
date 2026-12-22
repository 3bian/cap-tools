;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(explain T01
  "At run time an access fell outside the bounds of its capability or checked pointer. On RVY and CHERIoT the hardware checks every access against the capability's bounds. With capabilities in software (`-softcaps`, on RISC-V without CHERI hardware, which is not CHERI) the compiler inserts the check before each access through a capability; unsafe, foreign or assembly code can bypass it. Without capabilities (a target with no format) accesses are proven when compiling and there is no check at run time. An operation over slices (`add`, `mul` and the others on `(slice-mut T)` destinations) also traps T01 when its slices' lengths differ, on every target. Ordering two pointers or leases (`lt`, `le`, `gt`, `ge`) traps T01 where capabilities carry bounds and the two are not into one object.")
(explain T02
  "At run time a capability without a valid tag was used for an access or jump. A tag is lost when a capability is made from an integer, its bounds or permissions would grow, or it is copied as plain bytes. After memory is freed, a stale capability to it in unsafe code behaves differently on each realisation: CHERIoT clears it when it is next loaded (revocation on load), so using it traps here; RV64Y with revocation by the operating system clears it later, so a use before the sweep is not caught; CHERIoT in software (`rv32...-softcaps`) emulates CHERIoT's revocation on load, given an allocator that records what it frees; with RVY in software, and on RVY without revocation, the use is undefined. Safe code cannot hold such a capability, because the lease check proves it free of use after free; revocation is not what makes it safe.")
(explain T03
  "At run time an access needed a permission its capability does not have, such as store through a read-only capability. The hardware checks permissions on RVY and CHERIoT; with `-softcaps` inserted code checks the format's permissions. A capability loaded or stored without the capability permission loses its tag instead, except that CHERIoT traps a store of one.")
(explain T04
  "At run time a sealed capability was used, or unsealed with the wrong type. RVY and CHERIoT have sealing, and capabilities in software (`-softcaps`) emulate it, an object type in the descriptor; `deref` of a sealed capability is refused when compiled.")
(explain T05
  "At run time arithmetic written with the `.trap` form overflowed.")
(explain T06
  "At run time an integer division or remainder had a zero divisor.")
(explain T07
  "At run time control reached a point marked `unreachable`.")
(explain T08
  "Bounds could not be represented exactly in a compressed capability. Allocators and layouts pad and align so that this does not happen.")
(explain T09
  "The program executed an explicit `(trap n)`.")
(explain T11
  "At run time `(field v case.f)` read a field of a case the variant `v` does not hold. Check the case first with `switch` on `(tag v)`, which binds only the fields of the case it matched.")
