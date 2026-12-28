#!/bin/sh
# @file run.sh
# @brief Changes the code in small ways and tells which changes no test notices.
#        Run it in the development image, with cargo-mutants in the path:
#        sh xtask/mutants/run.sh core|elf OUTPUT [arguments of cargo mutants...]
# @author Santiago Caicedo
# @date 2026-12-28
# @since 0.7.0
# @copyright Apache-2.0
set -eu

# Prints the usage and stops.
usage() {
    echo "usage: run.sh core|elf OUTPUT [arguments of cargo mutants...]" >&2
    exit 2
}

[ $# -ge 2 ] || usage
part=$1
output=$2
shift 2

# The tests of a part are those that execute instructions or those that parse
# files. The comparison with the processor of this machine is among the first.
case $part in
    core)
        set -- --package tailjump-core \
            --test-package tailjump-core,tailjump-decode-iced,difftest,emulated "$@"
        ;;
    elf) set -- --package tailjump-elf --test-package tailjump-elf "$@" ;;
    *) usage ;;
esac

# More cases for each instruction than in the usual tests.
export TAILJUMP_CASES="${TAILJUMP_CASES:-500}"
# Each change compiles the tests again.
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
# The copies of the tree have targets of their own.
unset CARGO_TARGET_DIR

# In the container, /tmp is memory and too small for the copies.
mkdir -p "$output/copies"
output=$(CDPATH='' cd -- "$output" && pwd)
export TMPDIR="$output/copies"
status=0
cargo mutants --no-shuffle --output "$output" "$@" || status=$?
# 2 is that some survived and 3 that some never ended. The first is judged with
# the list of those that are known (cargo xtask mutants), and the second is a
# change that was noticed.
case $status in
    0 | 2 | 3) ;;
    *) exit "$status" ;;
esac
