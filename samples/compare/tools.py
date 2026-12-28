# @file tools.py
# @brief Gives every packed sample to the tools that tailjump is compared with.
# @details Runs inside the compare image, after samples/upx.sh and
#          `cargo xtask compare --prepare`. samples/compare/run.sh does all of it.
#          What comes out is in samples/out/compare: the files that are not equal
#          to the original in a directory for each tool, and RESULTS, with the
#          tool, the sample, the result, the milliseconds and a reason, separated
#          by tabs. The results are:
#          identical  the file is the original one, byte by byte;
#          file       there is a file, which `cargo xtask compare` judges;
#          nothing    there is no file;
#          same       (the ones that end in -run) it did what the original does;
#          other      (the ones that end in -run) it did something else.
#          RULES says which of the rules of rules.yar match some of the samples:
#          the original, the packed file, and what tailjump made of it.
# @author Santiago Caicedo
# @date 2026-12-28
# @since 1.0.0
# @copyright Apache-2.0
"""Gives every packed sample to the tools that tailjump is compared with."""

import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
OUT = HERE.parent / "out"
RESULTS = OUT / "compare"
RECOVERY = "/opt/tools/upx-recovery-tool"
# The slowest one is far below, unless it does not end.
SECONDS = 300
# For the rules: each release of UPX, its methods, what was edited, other
# compilers, the changed stub, and the packer of this repository.
SCANNED = [
    "table-static.upx-3.96",
    "table-static.upx-4.2.4",
    "table-static.upx-5.0.0",
    "table-static.upx-5.3.1",
    "table-static.upx-5.3.1-lzma",
    "table-glibc-static.upx-5.3.1",
    "table-dynamic.upx-5.3.1",
    "freestanding.upx-3.96",
    "freestanding.upx-5.3.1-lzma",
    "hello-static.upx-5.3.1",
    "hello-static.upx-5.3.1+all",
    "hello-static-pie.upx-5.3.1-lzma.all-edits",
    "hello-rust-static.upx-5.3.1",
    "hello-go-static.upx-5.3.1-lzma",
    "table-static.toypack-1",
    "table-static-pie.toypack-3-decoy-separate",
    "freestanding.toypack-2",
]
LINKERS = {
    "lib/ld-musl-x86_64.so.1": OUT / "linkers/ld-musl-x86_64.so.1",
    "lib64/ld-linux-x86-64.so.2": OUT / "linkers/ld-linux-x86-64.so.2",
    "lib/x86_64-linux-gnu/libc.so.6": Path("/lib/x86_64-linux-gnu/libc.so.6"),
    "lib/x86_64-linux-gnu/libgcc_s.so.1": Path("/lib/x86_64-linux-gnu/libgcc_s.so.1"),
}


def call(command, **options):
    """Runs a command; returns its code, or None, and the end of what it said."""
    try:
        done = subprocess.run(
            [str(part) for part in command],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            timeout=SECONDS,
            check=False,
            **options,
        )
    except subprocess.TimeoutExpired:
        return None, f"it did not end in {SECONDS} seconds"
    lines = done.stdout.decode(errors="replace").split("\n")
    lines = [line.strip() for line in lines if line.strip()]
    # UPX ends with a summary, and its reason is above.
    lines = [line for line in lines if line.startswith("upx: ")] or lines
    return done.returncode, lines[-1] if lines else ""


def tailjump(sample, output, _work):
    """The program of this repository, with the options that it has by default."""
    code, said = call([RESULTS / "tailjump-program", "unpack", "-o", output, sample["path"]])
    return output.exists(), f"code {code}; {said}"


def upx(sample, output, _work):
    """UPX itself, the release that packed the file."""
    code, said = call([f"/opt/upx/{sample['version']}/upx", "-q", "-d", "-o", output, sample["path"]])
    return code == 0, "" if code == 0 else re.sub(r"^upx: [^:]*: ", "", said)


def recovery(sample, output, work):
    """upx-recovery-tool, which repairs the headers, and then UPX.

    When it does not recognize the stub it is asked again with `-a`, as its help
    says. It writes no file if there is nothing to repair.
    """
    fixed = work / "fixed"
    command = ["python", "upxrecoverytool.py", "-i", sample["path"], "-o", fixed]
    code, said = call(command, cwd=RECOVERY)
    if "doesn't seem to be a UPX" in said:
        code, said = call([*command, "-a"], cwd=RECOVERY)
    path = fixed if fixed.exists() else sample["path"]
    right, reason = upx({**sample, "path": path}, output, work)
    state = "repaired" if fixed.exists() else f"not repaired ({said})" if code else "nothing to repair"
    return right, f"{state}; {reason}"


def unpacker(sample, output, _work):
    """The core of the Binary Ninja plugin upx-unpacker."""
    code, said = call(["python", HERE / "upx_unpacker_file.py", sample["path"], output])
    return code == 0, said


def dump(sample, output, _work, *options):
    """Qiling, stopped where the program starts, and a dump of its memory."""
    command = ["python", HERE / "qiling_dump.py", "dump", ROOTFS, sample["inside"], sample["original"], output]
    code, said = call([*command, *options])
    return code == 0 and output.exists(), said


def dump_complete(sample, output, work):
    """The same, with what its system calls lack."""
    return dump(sample, output, work, "--complete")


TOOLS = {
    "tailjump": tailjump,
    "upx": upx,
    "upx-recovery-tool": recovery,
    "upx-unpacker": unpacker,
    "qiling": dump,
    "qiling-complete": dump_complete,
}


def run_whole(sample, work, *options):
    """Runs the program in Qiling to its end, and compares it with the original."""
    output = work / "output"
    command = ["python", HERE / "qiling_dump.py", "run", ROOTFS, sample["inside"], sample["original"], output]
    code, said = call([*command, *options])
    if not output.exists():
        return "other", said
    found = (code, output.read_bytes())
    return ("same" if found == native(sample["original"]) else "other"), f"code {code}; {said}"


def native(original):
    """Runs the original program on this processor."""
    if original not in NATIVE:
        program = [original, "--version"]
        data = original.read_bytes()
        if b"/lib/ld-musl-x86_64.so.1\0" in data[:4096]:
            program.insert(0, LINKERS["lib/ld-musl-x86_64.so.1"])
        done = subprocess.run(program, stdout=subprocess.PIPE, env={}, check=False)
        NATIVE[original] = (done.returncode & 0xFF, done.stdout)
    return NATIVE[original]


def samples():
    """Lists the samples: those of UPX, and those of the packer of this repository."""
    for line in (OUT / "MANIFEST").read_text().splitlines():
        name, state = line.split()[:2]
        if state not in ("packed", "restubbed", "tampered", "evasive"):
            continue
        original, _, _ = name.partition(".upx-")
        version = re.search(r"(?:^|\.)upx-([0-9.]*[0-9])", name)[1]
        known = OUT / original if original != name else OUT / "upx-d" / name
        yield {"name": name, "path": OUT / name, "original": known, "version": version}
    for line in (RESULTS / "toypack/INDEX").read_text().splitlines():
        name, original = line.split()
        path = RESULTS / "toypack" / name
        yield {"name": name, "path": path, "original": OUT / original, "version": "5.3.1"}


def one(sample):
    """Gives a sample to every tool; returns the lines of the results."""
    lines = []

    def add(tool, result, begin, reason):
        elapsed = int((time.monotonic() - begin) * 1000)
        reason = re.sub(r"\S*/", "", reason).replace("\t", " ")[:160]
        lines.append(f"{tool}\t{sample['name']}\t{result}\t{elapsed}\t{reason}\n")

    # Qiling only opens what is below the root of the emulated system.
    sample["inside"] = Path(ROOTFS) / sample["name"]
    shutil.copyfile(sample["path"], sample["inside"])
    for name, tool in TOOLS.items():
        with tempfile.TemporaryDirectory() as work:
            output = Path(work) / "output"
            begin = time.monotonic()
            if name.startswith("qiling") and sample["name"].startswith("library"):
                add(name, "nothing", begin, "not run: a library is not a program")
                continue
            right, reason = tool(sample, output, Path(work))
            if right and name == "tailjump":
                # The rules need it, whatever it is.
                shutil.copyfile(output, RESULTS / name / sample["name"])
            if not right:
                add(name, "nothing", begin, reason)
            elif output.read_bytes() == sample["original"].read_bytes():
                add(name, "identical", begin, reason)
            else:
                add(name, "file", begin, reason)
                shutil.copyfile(output, RESULTS / name / sample["name"])
    if not sample["name"].startswith("library"):
        for name, options in (("qiling-run", []), ("qiling-complete-run", ["--complete"])):
            with tempfile.TemporaryDirectory() as work:
                begin = time.monotonic()
                result, reason = run_whole(sample, Path(work), *options)
                add(name, result, begin, reason)
    sample["inside"].unlink()
    return lines


def matches(path):
    """Returns the names of the rules that match a file."""
    command = ["yr", "scan", "--output-format", "ndjson", HERE / "rules.yar", path]
    done = subprocess.run([str(part) for part in command], stdout=subprocess.PIPE, check=True)
    found = [json.loads(line) for line in done.stdout.splitlines()]
    return {rule["identifier"] for file in found for rule in file["rules"]}


def scan(sample):
    """Compares what the rules find before and after; returns lines of text."""
    unpacked = RESULTS / "tailjump" / sample["name"]
    if not unpacked.exists():
        sys.exit(f"{sample['name']} was not unpacked")
    found = [matches(path) for path in (sample["original"], sample["path"], unpacked)]
    for rule in sorted(set().union(*found)):
        cells = ["yes" if rule in names else "no" for names in found]
        yield "\t".join([sample["name"], rule, *cells]) + "\n"


def main():
    """Runs everything, or the samples whose name has the text of the argument."""
    jobs = int(os.environ.get("JOBS", "2"))
    wanted = [sample for sample in samples() if all(part in sample["name"] for part in sys.argv[1:])]
    for path, source in LINKERS.items():
        target = Path(ROOTFS) / path
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, target)
        target.chmod(0o755)
    (Path(ROOTFS) / "proc").mkdir()
    for name in TOOLS:
        shutil.rmtree(RESULTS / name, ignore_errors=True)
        (RESULTS / name).mkdir(parents=True)
    with ThreadPoolExecutor(jobs) as pool, open(RESULTS / "RESULTS", "w") as results:
        for lines in pool.map(one, wanted):
            results.writelines(lines)
            results.flush()
    if len(sys.argv) == 1:
        known = {sample["name"]: sample for sample in wanted}
        with open(RESULTS / "RULES", "w") as rules:
            for name in SCANNED:
                rules.writelines(scan(known[name]))


NATIVE = {}
if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as ROOTFS:
        main()
