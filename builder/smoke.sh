#!/bin/sh
# @file smoke.sh
# @brief Smoke test of the built images through dev.sh: toolchains, isolation,
#        fuzzing and the sample compilers. Works on a copy under tmp-smoke/.
# @author Santiago Caicedo
# @date 2026-12-24
# @since 0.1.0
# @copyright Apache-2.0
set -eu

cd -- "$(dirname -- "$0")/.."
work=tmp-smoke

# Announces one step.
step() {
    printf '\n== %s\n' "$*"
}

# Fails when the given command succeeds.
must_fail() {
    if "$@"; then
        echo "smoke: expected to fail: $*" >&2
        exit 1
    fi
}

[ ! -e "$work" ] || { echo "smoke: $work already exists" >&2; exit 1; }
trap 'rm -rf "$work"' EXIT
trap 'exit 1' HUP INT TERM
mkdir "$work"
cp -R builder/probe "$work/probe"
manifest=$work/probe/Cargo.toml

step "stable toolchain and tools"
./dev.sh run cargo build --manifest-path "$manifest"
./dev.sh run cargo clippy --manifest-path "$manifest" --all-targets -- -D warnings
./dev.sh run cargo fmt --manifest-path "$manifest" --check
./dev.sh run cargo nextest run --manifest-path "$manifest"
./dev.sh run cargo build --manifest-path "$manifest" --target x86_64-unknown-none
./dev.sh run cargo auditable build --manifest-path "$manifest" --target x86_64-unknown-linux-musl
./dev.sh run cargo llvm-cov --version
./dev.sh run cargo deny --version
./dev.sh run cargo vet --version
./dev.sh run git --version

step "isolation: no network, read-only root, caller's uid"
./dev.sh run curl --version >/dev/null
must_fail ./dev.sh run curl -sS -m 5 https://example.com
must_fail ./dev.sh run touch /probe
must_fail ./dev.sh run touch .git/probe
[ "$(./dev.sh run id -u | tr -d '\r')" = "$(id -u)" ]

step "fuzzing on nightly"
./dev.sh fetch "$work/probe/fuzz"
./dev.sh nightly sh -c "cd $work/probe && cargo fuzz run --target x86_64-unknown-linux-gnu probe -- -max_total_time=10"

step "UPX releases"
./dev.sh samples sh -c 'set -e
for version in 3.96 4.2.4 5.0.0 5.3.1; do
    "/opt/upx/$version/upx" --version | head -n 1
done'

step "sample compilers"
cat >"$work/hello.asm" <<'ASM'
global _start
section .text
_start:     mov eax, 1
            mov edi, 1
            lea rsi, [rel message]
            mov edx, 10
            syscall
            mov eax, 60
            xor edi, edi
            syscall
message:    db "hello asm", 10
ASM
cat >"$work/hello.c" <<'C'
#include <stdio.h>
int main(void) { puts("hello c"); return 0; }
C
./dev.sh samples sh -c "set -e
cd $work
nasm -f elf64 -o hello-asm.o hello.asm
ld -o hello-asm hello-asm.o
gcc -static -O2 -o hello-c hello.c
./hello-asm
./hello-c"

step "disk usage"
./dev.sh disk
echo "smoke: all checks passed"
