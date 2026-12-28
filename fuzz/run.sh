#!/bin/sh
# @file run.sh
# @brief Runs the fuzz targets for a fixed time each, from seeds that it
#        generates. Run it in the nightly image:
#        ./dev.sh nightly sh fuzz/run.sh <seconds> [target...]
# @details WORKERS (default 1) is how many processes attack each target at the
#          same time. If LEDGER names a file, a line is added to it for each
#          target, with what was measured: the date, the target, the seconds of
#          processor time, the executions, `clean` or `failed`, and REVISION. The
#          fields are separated by tabs, and fuzz/ledger.sh adds the lines up.
# @author Santiago Caicedo
# @date 2026-12-24
# @since 0.1.0
# @copyright Apache-2.0
set -eu

fuzz=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
# The prebuilt cargo-fuzz is a musl binary and would take its own target.
triple=x86_64-unknown-linux-gnu

# Prints the usage and stops.
usage() {
    echo "usage: run.sh <seconds> [target...]" >&2
    exit 2
}

[ $# -ge 1 ] || usage
seconds=$1
shift
case $seconds in
    '' | *[!0-9]*) usage ;;
esac
workers=${WORKERS:-1}
case $workers in
    '' | 0 | *[!0-9]*) usage ;;
esac
# libFuzzer reads 0 as no limit.
[ "$seconds" -gt 0 ] || usage
[ $# -gt 0 ] || set -- parse headers truncate decode load disassemble step run syscall write unpack trace

log=$(mktemp)
clock=$(mktemp)
trap 'rm -f "$log" "$clock"' EXIT
trap 'exit 1' HUP INT TERM

# Prints the seconds of processor time of the processes that have ended.
# `times` has to run in this shell: another one would have no children.
spent() {
    times >"$clock"
    awk 'NR == 2 { gsub(/[ms]/, " "); print int($1 * 60 + $2 + $3 * 60 + $4) }' "$clock"
}

# Adds the line of a target to the ledger; the arguments are the target, the
# seconds and the result.
note() {
    [ -n "${LEDGER:-}" ] || return 0
    executions=$(sed -n 's/^#\([0-9]*\).*cov:.*/\1/p' "$log" | tail -n 1)
    printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$(date -u +%Y-%m-%d)" "$1" "$2" \
        "${executions:-0}" "$3" "${REVISION:-unknown}" >>"$LEDGER"
}

failed=
for target in "$@"; do
    corpus=$fuzz/corpus/$target
    case $target in
        decode)
            seeds=decode_seeds
            # An address, the longest instruction and a few bytes more.
            set -- -max_len=26
            ;;
        step)
            seeds=step_seeds
            # The longest code, and what the state takes when it is all in full.
            set -- -max_len=512
            ;;
        run)
            seeds=step_seeds
            set -- -max_len=560
            ;;
        syscall)
            # It finds the calls by itself.
            seeds=
            set -- -max_len=600
            ;;
        unpack)
            seeds=unpack_seeds
            # The limits and the longest program.
            set -- -max_len=517
            ;;
        trace)
            seeds=trace_seeds
            # A trace with a record of each kind.
            set -- -max_len=4096
            ;;
        *)
            seeds=seeds
            # 70000 bytes hold the header and the largest program header table.
            set -- -max_len=70000 -dict="$fuzz/elf.dict"
            ;;
    esac
    mkdir -p "$corpus"
    # Also with a corpus of another day, which does not have the new seeds.
    if [ -n "$seeds" ]; then
        cargo run --quiet --locked --manifest-path "$fuzz/Cargo.toml" --bin "$seeds" -- "$corpus"
    fi
    if [ "$workers" -gt 1 ]; then
        set -- "$@" -fork="$workers"
    fi
    echo "== $target: ${seconds}s, $workers at the same time"
    # Compiling is not fuzzing.
    cargo fuzz build --fuzz-dir "$fuzz" --target "$triple" "$target" >"$log" 2>&1 || {
        tail -n 80 "$log"
        exit 1
    }
    spent >"$log"
    before=$(cat "$log")
    result=clean
    if cargo fuzz run --fuzz-dir "$fuzz" --target "$triple" "$target" "$corpus" -- \
        -max_total_time="$seconds" -timeout=60 "$@" >"$log" 2>&1; then
        grep -E '^#[0-9]+.*cov:' "$log" | tail -n 1
    else
        tail -n 80 "$log"
        failed="$failed $target"
        result=failed
    fi
    # Not in a substitution, which is another shell.
    spent >"$clock.after"
    after=$(cat "$clock.after")
    rm -f "$clock.after"
    note "$target" "$((after - before))" "$result"
done

if [ -n "$failed" ]; then
    echo "run.sh: failed:$failed (reproducers are under fuzz/artifacts/)" >&2
    exit 1
fi
