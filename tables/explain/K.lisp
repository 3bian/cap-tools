;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(explain K001
  "A symbol is referenced but no input defines it.")
(explain K002
  "Two inputs define the same global symbol.")
(explain K003
  "A relocated value does not fit its field.")
(explain K004
  "The objects being linked were built for targets whose capability records differ (format, how capabilities are checked, or hybrid pointers), which cannot be mixed: for example `rv64imac` and `rv64imac-softcaps`.")
(explain K005
  "An object uses a relocation type the linker does not handle.")
(explain K006
  "An executable (static or `--pie`) is linked but no input defines its entry point, `_start` unless `--entry` names another. A program with no entry point would start at whatever happens to come first in `.text`, so the link fails instead. Link the start-up code (`cap build` and `cap-compat-gcc` add a hosted run time's; `-nostartfiles` and `-nostdlib` leave it out), or name the entry with `--entry`. Relocatable, shared and raw outputs need no entry point.")
(explain K007
  "An input to the linker is not a well-formed ELF object or `ar` archive: its header, a section table or a symbol table is malformed, or the file ends early. The file is named; it was damaged, cut short, or is not an object at all (a script or a text file passed as an input). Rebuild it.")
