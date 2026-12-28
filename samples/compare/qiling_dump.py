# @file qiling_dump.py
# @brief Runs one packed program in Qiling, and can stop it where the hidden
#        program starts and write it to a file.
# @details Qiling is an emulation framework and has no function to unpack. This is
#          the obvious script on top of its documented interface: a hook that
#          stops, `ql.mem.search` and `ql.mem.read`. It does not have to find the
#          start: it is told which one it is, from the original program.
#          usage: qiling_dump.py run|dump ROOTFS PROGRAM ORIGINAL OUTPUT [--complete]
#          `run` writes to OUTPUT what the program writes, and exits with its
#          code. `dump` writes the program, and exits with 0 only if there is one.
#          `--complete` adds what Qiling 1.4.11 lacks of Linux and the stubs of UPX
#          need: `memfd_create`, the rest of the last page of a file that is
#          mapped, and the entry AT_BASE of the auxiliary vector.
# @author Santiago Caicedo
# @date 2026-12-28
# @since 1.0.0
# @copyright Apache-2.0
"""Runs one packed program in Qiling, and can write the hidden one to a file."""

import os
import struct
import sys

from qiling import Qiling
from qiling.const import QL_INTERCEPT, QL_VERBOSE
from qiling.extensions import pipe
from qiling.os.filestruct import ql_file

PT_LOAD = 1
PT_INTERP = 3
ET_DYN = 3
AT_BASE = 7
AT_HWCAP2 = 26
# What was in the mappings of memfd_create, by the name of the file.
PAGES = {}
FILES = []


def headers(read):
    """Returns the type, the entry point and the program headers of an ELF file.

    `read` takes an offset and a size.
    """
    header = read(0, 64)
    kind = struct.unpack_from("<H", header, 16)[0]
    entry, table = struct.unpack_from("<QQ", header, 24)
    size, count = struct.unpack_from("<HH", header, 54)
    if size != 56 or not 0 < count < 64:
        raise ValueError("not a table of program headers")
    names = ("type", "flags", "offset", "vaddr", "paddr", "filesz", "memsz", "align")
    rows = [struct.unpack("<IIQQQQQQ", read(table + 56 * row, 56)) for row in range(count)]
    return kind, entry, [dict(zip(names, row)) for row in rows]


def first_code(path, rootfs):
    """Returns where execution leaves the stub, and the bytes that are there.

    For a dynamic program it is the start of its dynamic linker.
    """
    with open(path, "rb") as file:
        data = file.read()

    def read(offset, size):
        return data[offset : offset + size]

    kind, entry, segments = headers(read)
    for segment in segments:
        if segment["type"] == PT_INTERP:
            linker = read(segment["offset"], segment["filesz"]).rstrip(b"\0").decode()
            return first_code(os.path.join(rootfs, linker.lstrip("/")), rootfs)
    for segment in segments:
        inside = entry - segment["vaddr"]
        if segment["type"] == PT_LOAD and 0 <= inside < segment["filesz"]:
            return kind, entry, read(segment["offset"] + inside, 16)
    raise ValueError("the entry point is in no segment")


def memfd_create(ql, _name, _flags):
    """The system call that Qiling 1.4.11 lacks and the stubs of UPX 5 use.

    It is a file of the emulated system, because Qiling asks for its path to
    change its size.
    """
    path = os.path.join(ql.rootfs, f"memfd-{os.getpid()}-{len(FILES)}")
    FILES.append(path)
    for free, taken in enumerate(ql.os.fd):
        if taken is None:
            ql.os.fd[free] = ql_file.open(path, os.O_RDWR | os.O_CREAT, 0o700)
            return free
    return -24


def remember(ql, address, _size):
    """Before a mapping of such a file goes away, keeps its pages."""
    for begin, end, _, label, _ in ql.mem.get_mapinfo():
        name = label.rpartition(" ")[2]
        if begin == address and name.startswith("memfd-"):
            PAGES[name] = bytes(ql.mem.read(begin, end - begin))


def recall(ql, _address, _size, _protection, _flags, number, _offset, mapped):
    """When the file is mapped again, puts back what is after its end.

    The stub writes its last instructions after the contents of the file, in the
    rest of the page. Linux keeps them, and Qiling only copies the contents.
    """
    file = ql.os.fd[number] if number < len(ql.os.fd) else None
    name = os.path.basename(file.name) if isinstance(file, ql_file) else ""
    if name in PAGES and mapped > 0:
        ql.mem.write(mapped, PAGES[name])


def add_base(ql):
    """Gives a static program the entry AT_BASE, which Linux always does.

    The stub writes there where it put the dynamic linker, and gives up without
    the entry. It takes the place of AT_HWCAP2, which no stub reads.
    """
    address = ql.arch.regs.arch_sp
    # The count of arguments, the arguments, a zero, the environment and a zero.
    address += 8 * (ql.mem.read_ptr(address, 8) + 2)
    while ql.mem.read_ptr(address, 8):
        address += 8
    address += 8
    entries = {}
    while key := ql.mem.read_ptr(address, 8):
        entries[key] = address
        address += 16
    if AT_BASE not in entries and AT_HWCAP2 in entries:
        ql.mem.write_ptr(entries[AT_HWCAP2], AT_BASE, 8)
        ql.mem.write_ptr(entries[AT_HWCAP2] + 8, 0, 8)


def hidden(ql, stopped):
    """Finds the program in memory, and returns it as a file."""
    for base in ql.mem.search(b"\x7fELF\x02\x01"):
        if base & 0xFFF:
            continue

        def read(offset, size, base=base):
            return bytes(ql.mem.read(base + offset, size))

        try:
            kind, entry, segments = headers(read)
            loads = [segment for segment in segments if segment["type"] == PT_LOAD]
            lowest = min(segment["vaddr"] - segment["offset"] for segment in loads)
            slide = base - lowest if kind == ET_DYN else 0
            dynamic = any(segment["type"] == PT_INTERP for segment in segments)
            if not dynamic and entry + slide != stopped:
                continue
            out = bytearray(max(segment["offset"] + segment["filesz"] for segment in loads))
            for segment in loads:
                part = ql.mem.read(segment["vaddr"] + slide, segment["filesz"])
                out[segment["offset"] : segment["offset"] + segment["filesz"]] = part
            return bytes(out)
        except Exception:  # Not this one: what follows the magic can be anything.
            continue
    return None


def main():
    """Runs the program, and leaves no file in the emulated system."""
    try:
        code = run()
    finally:
        for path in FILES:
            os.unlink(path)
    # At once: what is left of the emulator can take part in a normal exit.
    sys.stdout.flush()
    os._exit(code)


def run():
    """Runs the program; returns the exit code."""
    mode, rootfs, program, original, output, *options = sys.argv[1:]
    try:
        ql = Qiling([program, "--version"], rootfs, env={}, verbose=QL_VERBOSE.OFF)
    except RuntimeError:
        sys.exit("its loader refuses segments that overlap")
    if "--complete" in options:
        add_base(ql)
        ql.os.set_syscall("memfd_create", memfd_create)
        ql.os.set_syscall("munmap", remember, QL_INTERCEPT.ENTER)
        ql.os.set_syscall("mmap", recall, QL_INTERCEPT.EXIT)
    ql.os.stdout = pipe.SimpleOutStream(1)
    if mode == "run":
        ql.run()
        with open(output, "wb") as file:
            file.write(ql.os.stdout.getvalue())
        return ql.os.exit_code & 0xFF

    kind, entry, code = first_code(original, rootfs)
    stopped = []

    def look(ql, address=None, _size=None):
        address = ql.arch.regs.arch_pc if address is None else address
        if address & 0xFFF == entry & 0xFFF and ql.mem.read(address, len(code)) == code:
            stopped.append(address)
            ql.emu_stop()

    if kind == ET_DYN:
        ql.hook_block(look)
    else:
        ql.hook_address(look, entry)
    ql.run()
    if not stopped:
        sys.exit("it never got to the start of the program")
    data = hidden(ql, stopped[0])
    if data is None:
        sys.exit("it got to the start, and there is no whole program in memory")
    with open(output, "wb") as file:
        file.write(data)
    return 0


main()
