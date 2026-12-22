;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(explain B001
  "cap-make could not read a file it was given or needs. Project files are Cap LISP and end in `.lisp`; cheriot-compose's TOML files are not read. A file that cannot be opened, or that has a reader error, is reported with its line and column. The build folder's own files (resolved.lisp, record.lisp) are reported here too when they cannot be written.")
(explain B002
  "A top-level form in a project file is not one cap-make knows. A project file holds only `project`, `board`, `compartment`, `library` and `firmware` forms, each written (HEAD NAME {...}). `cap-make --help-forms` prints them all.")
(explain B003
  "A map has a key its form does not take. The message suggests the nearest key. `cap-make --help-forms` lists every key with what it is for.")
(explain B004
  "A key the form needs is missing, such as a thread's `:entry` or a compartment's `:sources`, or the project names no board. Add the key to the map the message points at.")
(explain B005
  "A value has the wrong kind: a string where a name (a symbol) belongs, a vector where a map belongs, a keyword that is not one of those allowed, or a size that breaks a rule (a stack size is a positive multiple of 16 bytes). The message says what was expected.")
(explain B006
  "A form, or a key in one map, is given twice. Change one of them. To change a form from another file, use an overlay (`--overlay FILE`), whose forms are merged over the project's.")
(explain B007
  "Project files include each other in a loop, or boards inherit from each other in a loop. The message names the files or boards in the loop. Remove one of the links.")
(explain B008
  "A name is used that nothing defines: a board, compartment, library or firmware, or a thread's compartment that is not in the firmware's `:compartments`. The message suggests the nearest defined name. With several firmware forms, choose one with `--firmware`.")
(explain B009
  "A form in a project value could not be evaluated. Project files may use only if, cond, let, for, concat, merge, str, get, =, not, and, or, +, -, *, board?, mode? and defined?, and each takes the kinds of value its message names. There are no functions and no recursion.")
(explain B010
  "Evaluating the project took more than 2^20 steps, which only deeply nested `for` forms can do. Make the generated lists smaller, or write some of them out as data.")
(explain B011
  "A tool cap-make ran exited with a failure, or one of its output folders could not be made. The tool's own diagnostics are printed above this one; `cap-make explain ID` shows the step and where its inputs came from, and `--verbose` prints the command.")
(explain B013
  "The project needs more room than one of cap-make's fixed tables has: values, files, operations, bindings, include depth or a string's length. Split the project, or raise the limit named in the message.")
(explain B014
  "`cap-make explain` was given an operation id the plan does not have. `cap-make plan` lists every id.")
(explain B015
  "The firmware records how many unsafe regions its units have (`:unsafe-regions N`), and this build counted a different number of `unsafe_region` facts. An unsafe region comes only from a part's `:ignore [:spatial :temporal]`. A higher count means new code gave up a guarantee; a lower one means a region was proved safe. Check which, then update the recorded number.")
