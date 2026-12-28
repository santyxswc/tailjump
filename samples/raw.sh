#!/bin/sh
# @file raw.sh
# @brief Runs the shellcode of the samples in the emulator and checks what the
#        report says about it, its trace and its coverage.
# @details Runs inside the stable image, after samples/build.sh and
#          cargo build --release -p tailjump-cli: ./dev.sh sh samples/raw.sh.
#          TAILJUMP names another binary to test.
# @author Santiago Caicedo
# @date 2026-12-27
# @since 0.5.0
# @copyright Apache-2.0
set -eu

cd "$(dirname -- "$0")/.."
export LC_ALL=C
tailjump=${TAILJUMP:-${CARGO_TARGET_DIR:-target}/release/tailjump}
raw=samples/out/raw
failures=0

[ -d "$raw" ] || {
    echo 'raw.sh: there are no samples; build them first' >&2
    exit 1
}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
trap 'exit 1' HUP INT TERM

# Reports a failed check and goes on.
fail() {
    echo "FAIL $*" >&2
    failures=$((failures + 1))
}

# Runs a command of tailjump on bare code, which has to end with code 0. The
# report is in $work/report. The arguments are the command, the sample and more
# options.
emulate() {
    command=$1
    sample=$2
    shift 2
    code=0
    "$tailjump" "$command" --raw "$raw/$sample.bin" "$@" >"$work/report" 2>"$work/errors" || code=$?
    [ "$code" -eq 0 ] || fail "$sample: exit code 0, got $code: $(cat "$work/errors")"
}

# Checks that the report has a line that is exactly this one.
says() {
    grep -qxF -- "$1" "$work/report" || fail "$sample: the report does not say: $1"
}

emulate run write
says 'outcome      exited with code 0'
says '  stdout  hello from tailjump'
says '  0x40000b  write(fd=1, buf="hello from tailjump\x0a", count=20) = 20'

emulate run read
says 'outcome      exited with code 0'
says '  0x40000e  open(pathname="/etc/hostname", flags=O_RDONLY, mode=0000) = -1 ENOENT'
says '  0x400026  openat(dirfd=AT_FDCWD, pathname="/proc/self/exe", flags=O_RDONLY|O_CLOEXEC, mode=0000) = 3'

# There is a socket and no network. The report has where the program wanted to go.
emulate run connect
says 'outcome      asked to run another program, /bin/sh, which the emulator does not run'
says '  0x40000b  socket(domain=AF_INET, type=SOCK_STREAM, protocol=0) = 3'
says '  0x40001c  connect(sockfd=3, addr=192.0.2.1:4444, addrlen=16) = -1 ENETUNREACH'
says '  0x400043  execve(pathname="/bin/sh", argv=["/bin/sh", "-i"], envp=0x0)'

# The program that was encrypted is in the new file, and works without the rest.
# The first segment is at 4096 in it, and the program after 31 bytes of code.
emulate unpack encoded -o "$work/rebuilt" --trace "$work/unpack.jsonl" --cov "$work/unpack.drcov"
says 'verdict      confirmed, the program starts at 0x40001f'
size=$(wc -c <"$raw/encoded.program")
tail -c +4128 "$work/rebuilt" | head -c "$size" | cmp -s - "$raw/encoded.program" ||
    fail 'encoded: the new file does not have the program that was hidden'
"$tailjump" run "$work/rebuilt" | grep -qxF '  stdout  hello from tailjump' ||
    fail 'encoded: the new file does not work'

# The analysis sees what a run sees.
emulate run encoded --trace "$work/run.jsonl" --cov "$work/run.drcov"
cmp -s "$work/run.jsonl" "$work/unpack.jsonl" || fail 'encoded: the two traces are different'
head -n 1 "$work/unpack.drcov" | grep -qxF 'DRCOV VERSION: 2' || fail 'encoded: it is not drcov'
grep -aq ', rebuilt$' "$work/unpack.drcov" || fail 'encoded: the new file is not in the coverage'

[ "$failures" -eq 0 ] || {
    echo "raw.sh: $failures checks failed" >&2
    exit 1
}
echo 'raw.sh: 4 samples checked'
