;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(explain L001
  "A value is used after ownership of it was moved elsewhere. Use it before the move, or move a copy.")
(explain L002
  "Storage is used after it was freed. The fix usually moves the free after the last use, or removes the later use.")
(explain L003
  "Two leases on the same storage conflict: a write lease overlaps another lease. End one lease before the other starts.")
(explain L004
  "A lease is still live when the owner it borrows from goes away. Shorten the lease or keep the owner alive longer.")
(explain L005
  "A function returns a lease to one of its own locals, which ends when the function returns. Return the value itself or a lease the caller gave.")
(explain L006
  "A region declared as written by a function is not written on every path.")
(explain L007
  "An owner is freed while a lease on it is still live. End the lease first.")
(explain L008
  "Storage is read before anything was written to it.")
(explain L009
  "A capability or an owning pointer is copied with a plain byte copy, which loses its tag or duplicates ownership. Use a typed copy or a move.")
(explain L010
  "A function whose parameter is `{:initializes true}` returns while part of what that parameter points to is still unwritten. The attribute promises the caller that every part is written when the function returns, so the caller may read it. Write the part on every path to each return (a constructor's member initialiser, an assignment, or a call whose parameter is `{:initializes true}` itself), or drop the attribute. A part written only where the check cannot follow is warning W021 instead.")
