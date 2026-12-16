#!/usr/bin/env python3
import os, shutil, sys

zig = shutil.which("zig") or "/opt/homebrew/bin/zig"
args = ["--unwindlib=libunwind"]
for a in sys.argv[1:]:
    if a in (
        "-nolibc",
        "--unwindlib=none",
        "-Wl,-Bdynamic",
        "-Wl,-Bstatic",
        "-nodefaultlibs",
        "-l:libpthread.a",
        "-lgcc_eh",
        "-lgcc",
        "-lmingwex",
        "-lmingw32",
        "-lmsvcrt",
        "-lunwind",
    ):
        continue
    if a.endswith(("crt2.o", "dllcrt2.o", "rsbegin.o", "rsend.o")):
        continue
    if a == "-lsynchronization":
        args.append("-lapi-ms-win-core-synch-l1-2-0")
        continue
    if a == "-lwindows.0.52.0":
        args.append("-l:libwindows.0.52.0.a")
        continue
    args.append(a)

os.execv(zig, [zig, "c++", "-target", "x86_64-windows-gnu"] + args)
