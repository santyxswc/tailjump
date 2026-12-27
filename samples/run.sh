#!/bin/sh
# @file run.sh
# @brief Runs every sample inside the emulator and compares the ones that it
#        supports with the processor of this machine.
# @details Runs inside the stable image, after samples/build.sh and
#          cargo build --release -p tailjump-cli: ./dev.sh sh samples/run.sh.
#          The samples that the emulator does not support yet have to stop with
#          a documented exit code. The table says what stops them.
#          TAILJUMP names another binary to test.
# @author Santiago Caicedo
# @date 2026-12-27
# @since 0.3.0
# @copyright Apache-2.0
set -eu

cd "$(dirname -- "$0")/.."
export LC_ALL=C
tailjump=${TAILJUMP:-${CARGO_TARGET_DIR:-target}/release/tailjump}
out=samples/out
manifest=$out/MANIFEST
failures=0
# A sample that gets stuck without what it asked for does not take long.
most_instructions=20000000

# Prints an error and stops.
die() {
    echo "run.sh: $*" >&2
    exit 1
}

# Reports a failed check and goes on.
fail() {
    echo "FAIL $*" >&2
    failures=$((failures + 1))
}

# Prints what the program wrote to one stream, from the report in text.
written() {
    sed -n "s/^  $1  //p" "$work/report"
}

# Prints the first lines that are different in what the program wrote to one
# stream, here and in the emulator, without anything that a terminal obeys. The
# answer can depend on the machine, so it also says what machine it is.
show_difference() {
    levels=4
    if grep -qw la57 /proc/cpuinfo; then levels=5; fi
    {
        echo "kernel $(uname -r), page tables of $levels levels, $1:"
        written "$1" | diff -a -U 1 --label 'this machine' --label emulator "$work/$1" - |
            head -n 40 | cut -c 1-200 | cat -v
    } | sed 's/^/    /' >&2
}

# Runs a program on this machine and in the emulator, and compares what it writes
# and its exit code. The arguments are the program and those that it receives.
# What it writes has to be printable, and end in a line break.
conform() {
    program=$1
    shift
    expected=0
    "$program" "$@" >"$work/stdout" 2>"$work/stderr" || expected=$?
    code=0
    "$tailjump" run --argv0 "$program" --strict-syscalls "$program" -- "$@" >"$work/report" 2>"$work/errors" || code=$?
    if [ "$program" = "$out/conformance/errors" ]; then
        # It makes a system call that does not exist, to see the error.
        code=0
        "$tailjump" run --argv0 "$program" "$program" -- "$@" >"$work/report" 2>"$work/errors" || code=$?
    fi
    [ "$code" -eq 0 ] || fail "$program: exit code 0, got $code: $(cat "$work/errors")"
    grep -q "^outcome      exited with code $expected\$" "$work/report" ||
        fail "$program: exit code $expected, got: $(grep '^outcome' "$work/report")"
    for stream in stdout stderr; do
        written "$stream" | cmp -s - "$work/$stream" || {
            fail "$program: another $stream"
            show_difference "$stream"
        }
    done
    "$tailjump" run --format json "$program" -- "$@" >"$work/first" 2>/dev/null || true
    "$tailjump" run --format json "$program" -- "$@" >"$work/second" 2>/dev/null || true
    cmp -s "$work/first" "$work/second" || fail "$program: two runs give different reports"
    conformant=$((conformant + 1))
}

# Runs a packed sample as conform does, with several arguments, which change
# where its stack is.
conform_packed() {
    conform "$out/$1"
    conform "$out/$1" one 'two words' ''
    packed=$((packed + 1))
}

# Prints the kind of a sample, for the table: its name and its state.
kind() {
    case $2 in
        plain | lookalike | mistaken)
            name=${1%.stripped}
            name=${name%.nosections}
            printf '%s\n' "$name"
            ;;
        *)
            version=$(printf '%s\n' "$1" | sed 's/^\(.*\.\)\{0,1\}upx-\([0-9.]*[0-9]\).*/\2/')
            case $1 in
                *-dynamic.*) printf 'UPX %s, dynamic\n' "$version" ;;
                library.*) printf 'UPX %s, library\n' "$version" ;;
                *-pie.*) printf 'UPX %s, static-pie\n' "$version" ;;
                *) printf 'UPX %s, static\n' "$version" ;;
            esac
            ;;
    esac
}

# Runs one sample and records what stopped it: its name and its state.
survey() {
    code=0
    "$tailjump" run --max-instructions "$most_instructions" "$out/$1" >"$work/report" 2>"$work/errors" || code=$?
    case $code in
        0 | 5 | 6 | 7) ;;
        *) fail "$1: a documented exit code, got $code: $(head -n 3 "$work/errors")" ;;
    esac
    why=$(sed -n 's/^outcome      //p' "$work/report")
    [ -n "$why" ] || why=$(sed 's/^tailjump: [^ ]* //' "$work/errors")
    # Without what changes from one sample to the next.
    why=$(printf '%s\n' "$why" | sed 's/ ([0-9a-f ]*) at 0x.*//; s/ at 0x[0-9a-f]*//g; s/address 0x[0-9a-f]*/an address/')
    calls=$(sed -n 's/^  0x[0-9a-f]*  \([a-z0-9_]*\) ([0-9]*) .*/\1/p' "$work/report" | awk '!seen[$0]++' | tr '\n' ' ')
    # arch_prctl is the first thing that musl asks for, so the original program
    # has started. That it started as on this machine is what
    # cargo xtask syscall-diff checks.
    case $(kind "$1" "$2"),$code,$calls in
        UPX*,\ static*,0,* | UPX*,\ static*,5,* | UPX*,\ static*,7,arch_prctl\ *) ;;
        UPX*,\ static*) fail "$1: it does not reach the original program: $why" ;;
    esac
    printf '%s\t%s\t%s\t%s\n' "$(kind "$1" "$2")" "$code" "$why" "${calls% }" >>"$work/survey"
}

[ -x "$tailjump" ] || die "$tailjump is missing, build it first"
[ -f "$manifest" ] || die "$manifest is missing, run samples/build.sh first"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
trap 'exit 1' HUP INT TERM
: >"$work/survey"

conformant=0
packed=0
for program in hello-asm hello-asm-writable bss-asm blob-bss-asm freestanding freestanding-pie; do
    for variant in "$program" "$program.stripped" "$program.nosections"; do
        conform "$out/$variant"
    done
done
conform "$out/conformance/strings"
conform "$out/conformance/errors"
conform "$out/conformance/stack"
conform "$out/conformance/stack" one 'two words' '' ../../three
conform "$out/conformance/calls"
# Those whose original program needs nothing that the emulator does not have.
while read -r sample state _; do
    case $state in
        packed | tampered | evasive) ;;
        *) continue ;;
    esac
    case $sample in
        hello-asm.* | hello-asm-writable.* | bss-asm.* | blob-bss-asm.* | freestanding.* | \
            freestanding-pie.*) conform_packed "$sample" ;;
    esac
done <"$manifest"
[ "$packed" -ge 100 ] || fail "only $packed packed samples run to their end"
echo "the same output and exit code as on this machine: $conformant runs, $packed packed samples"
echo

files=0
while read -r sample state _; do
    case $state in
        refused | broken | same) continue ;;
    esac
    survey "$sample" "$state"
    files=$((files + 1))
done <"$manifest"

echo 'what stops each kind of sample: files, kind, exit code, outcome, unknown system calls'
sort "$work/survey" | uniq -c | awk '{
    count = $1
    sub(/^ *[0-9]+ /, "")
    split($0, field, "\t")
    printf "%5d  %-22s %s  %s%s\n", count, field[1], field[2], field[3], \
        field[4] == "" ? "" : " [" field[4] "]"
}'
echo

# An empty or partial manifest must not pass.
[ "$files" -ge 500 ] || fail "only $files samples"
[ "$failures" -eq 0 ] || die "$failures checks failed"
echo "all checks passed: $files samples"
