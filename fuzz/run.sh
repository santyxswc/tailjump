#!/bin/sh
# @file run.sh
# @brief Runs the fuzz targets for a fixed time each, from seeds that it
#        generates. Run it in the nightly image:
#        ./dev.sh nightly sh fuzz/run.sh <seconds> [target...]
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
# libFuzzer reads 0 as no limit.
[ "$seconds" -gt 0 ] || usage
[ $# -gt 0 ] || set -- parse headers truncate decode load disassemble step run syscall write unpack trace

log=$(mktemp)
trap 'rm -f "$log"' EXIT
trap 'exit 1' HUP INT TERM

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
    echo "== $target: ${seconds}s"
    if cargo fuzz run --fuzz-dir "$fuzz" --target "$triple" "$target" "$corpus" -- \
        -max_total_time="$seconds" -timeout=60 "$@" >"$log" 2>&1; then
        grep -E '^#[0-9]+.*cov:' "$log" | tail -n 1
    else
        tail -n 80 "$log"
        failed="$failed $target"
    fi
done

if [ -n "$failed" ]; then
    echo "run.sh: failed:$failed (reproducers are under fuzz/artifacts/)" >&2
    exit 1
fi
