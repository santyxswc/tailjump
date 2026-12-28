#!/bin/sh
# @file run.sh
# @brief Runs every sample inside the emulator and compares the ones that it
#        supports with the processor of this machine.
# @details Runs inside the stable image, after samples/build.sh and
#          cargo build --release -p tailjump-cli: ./dev.sh sh samples/run.sh.
#          Every static one in C has to do the same in both, but for the
#          position-independent one with glibc. The others have to stop with a
#          documented exit code. The table says what stops them.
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
# The longest one, the program of UPX 3.96, needs 146 million.
most_instructions=200000000
# The environment of the programs, here and in the emulator. With another
# language, glibc looks for its files, which do not exist in the emulator.
environment='LANG=C HOME=/home/user'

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

# Runs a program on this machine, with an empty input and pipes as outputs, as the
# emulator says that they are. What it writes goes to files, and its exit code
# to $expected.
run_here() {
    # shellcheck disable=SC2086 # the variables are separate words
    {
        code=0
        env -i $environment "$@" </dev/null 2>"$work/stderr.pipe" || code=$?
        echo "$code" >"$work/code"
    } | cat >"$work/stdout" &
    cat <"$work/stderr.pipe" >"$work/stderr"
    wait
    expected=$(cat "$work/code")
}

# Runs a program in the emulator with the same name, arguments and environment.
# The first argument has the options, which are separate words.
run_there() {
    options=$1
    program=$2
    shift 2
    # shellcheck disable=SC2046,SC2086 # they are separate words
    "$tailjump" run $options --clear-env $(printf -- '--env %s ' $environment) \
        --argv0 "$program" "$program" -- "$@"
}

# Runs a program on this machine and in the emulator, and compares what it writes
# and its exit code. The arguments are the program and those that it receives.
# What it writes has to be printable, and end in a line break.
conform() {
    program=$1
    # A system call that the emulator does not have is a failure, but for the
    # program that makes one that does not exist, and for those of glibc, which
    # work with a kernel that does not have rseq.
    case $program in
        "$out/conformance/errors" | "$work"/glibc-* | "$out"/*-glibc-*) strict= ;;
        *) strict=--strict-syscalls ;;
    esac
    run_here "$@"
    code=0
    run_there "$strict" "$@" >"$work/report" 2>"$work/errors" || code=$?
    [ "$code" -eq 0 ] || fail "$program: exit code 0, got $code: $(cat "$work/errors")"
    grep -q "^outcome      exited with code $expected\$" "$work/report" ||
        fail "$program: exit code $expected, got: $(grep '^outcome' "$work/report")"
    for stream in stdout stderr; do
        written "$stream" | cmp -s - "$work/$stream" || {
            fail "$program: another $stream"
            show_difference "$stream"
        }
    done
    run_there '--format json' "$@" >"$work/first" 2>/dev/null || true
    run_there '--format json' "$@" >"$work/second" 2>/dev/null || true
    cmp -s "$work/first" "$work/second" || fail "$program: two runs give different reports"
    conformant=$((conformant + 1))
}

# Runs a program that uses x87, which the emulator does not have. It has to stop
# at the first instruction of it, which is the second argument, and say so.
needs_x87() {
    code=0
    "$tailjump" run "$1" >"$work/report" 2>/dev/null || code=$?
    [ "$code" -eq 6 ] || fail "$1: exit code 6, got $code"
    grep -q "^outcome      the emulator does not have the instruction .*$2" "$work/report" ||
        fail "$1: another outcome: $(grep '^outcome' "$work/report")"
    x87=$((x87 + 1))
}

# Runs a packed sample as conform does, with several arguments, which change
# where its stack is.
conform_packed() {
    conform "$out/$1" one 'two words' ''
    packed=$((packed + 1))
}

# Tells whether the emulator lacks something that the runtime of a sample needs.
is_beyond() {
    case $1 in
        hello-go-* | hello-rust-* | hello-glibc-static-pie*) return 0 ;;
        *) return 1 ;;
    esac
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
            case $1 in *+*) version="$version, another stub" ;; esac
            case $1 in
                hello-go-*) version="$version, Go" ;;
                hello-rust-*) version="$version, Rust" ;;
                *-glibc-*) version="$version, glibc" ;;
            esac
            case $1 in
                *-dynamic.*) printf 'UPX %s, dynamic\n' "$version" ;;
                library.*) printf 'UPX %s, library\n' "$version" ;;
                *-pie.*) printf 'UPX %s, static-pie\n' "$version" ;;
                *) printf 'UPX %s, static\n' "$version" ;;
            esac
            ;;
    esac
}

# Runs one sample, and records what stopped it: its name and its state.
survey() {
    code=0
    "$tailjump" run --max-instructions "$most_instructions" "$out/$1" >"$work/report" 2>"$work/errors" || code=$?
    record_end "$1" "$2"
}

# Records what stopped the sample whose report was the last one: its name and
# its state.
record_end() {
    case $code in
        0 | 5 | 6 | 7) ;;
        *) fail "$1: a documented exit code, got $code: $(head -n 3 "$work/errors")" ;;
    esac
    why=$(sed -n 's/^outcome      //p' "$work/report")
    [ -n "$why" ] || why=$(sed 's/^tailjump: [^ ]* //' "$work/errors")
    # Without what changes from one sample to the next.
    why=$(printf '%s\n' "$why" | sed 's/ ([0-9a-f ]*) at 0x.*//; s/ at 0x[0-9a-f]*//g; s/address 0x[0-9a-f]*/an address/')
    calls=$(sed -n 's/^  0x[0-9a-f]*  \([a-z0-9_]*\) ([0-9]*) .*/\1/p' "$work/report" | awk '!seen[$0]++' | tr '\n' ' ')
    # A static program ends by itself.
    is_beyond "$1" || case $(kind "$1" "$2"),$code in
        UPX*,\ dynamic,* | UPX*,\ library,* | *-dynamic*,* | library*,* | *,0) ;;
        *) fail "$1: it does not run to its end: $why" ;;
    esac
    printf '%s\t%s\t%s\t%s\n' "$(kind "$1" "$2")" "$code" "$why" "${calls% }" >>"$work/survey"
}

[ -x "$tailjump" ] || die "$tailjump is missing, build it first"
[ -f "$manifest" ] || die "$manifest is missing, run samples/build.sh first"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkfifo "$work/stderr.pipe"
trap 'exit 1' HUP INT TERM
: >"$work/survey"

conformant=0
packed=0
x87=0
plain=0
files=0
for program in strings errors stack calls process generates generates-pie; do
    conform "$out/conformance/$program"
done
conform "$out/conformance/stack" one 'two words' '' ../../three
for program in "$out"/conformance/libc-* "$out"/conformance/clock-*; do
    conform "$program"
    conform "$program" one 'two words' ''
done
for program in "$out"/conformance/float-*; do
    needs_x87 "$program" fld
done
# The same with glibc, which is in this image and not in the one of the samples.
for program in hello libc clock float; do
    cc -std=c11 -O2 -static -o "$work/glibc-$program" "samples/src/$program.c"
    case $program in
        float) needs_x87 "$work/glibc-$program" fnstcw ;;
        *) conform "$work/glibc-$program" one 'two words' '' ;;
    esac
done
# Every sample. The static ones run to their end, but for those of some compilers.
while read -r sample state _; do
    case $state in
        refused | broken | same) continue ;;
    esac
    files=$((files + 1))
    case $sample in
        library* | *-dynamic*)
            survey "$sample" "$state"
            continue
            ;;
    esac
    if is_beyond "$sample"; then
        survey "$sample" "$state"
        continue
    fi
    case $sample,$state in
        upx-*)
            conform "$out/$sample" one 'two words' ''
            conform "$out/$sample"
            ;;
        *,plain | *,lookalike | *,mistaken)
            conform "$out/$sample"
            plain=$((plain + 1))
            ;;
        *) conform_packed "$sample" ;;
    esac
    # The report of the comparison is still there.
    record_end "$sample" "$state"
done <"$manifest"
[ "$packed" -ge 400 ] || fail "only $packed packed samples run to their end"
[ "$plain" -ge 50 ] || fail "only $plain programs run to their end"
[ "$x87" -ge 11 ] || fail "only $x87 programs that use x87"
echo "the same output and exit code as on this machine: $conformant runs, $plain samples and $packed packed ones"
echo "stopped at an instruction of x87: $x87"
echo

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
[ "$files" -ge 660 ] || fail "only $files samples"
[ "$failures" -eq 0 ] || die "$failures checks failed"
echo "all checks passed: $files samples"
