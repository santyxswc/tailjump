#!/bin/sh
# @file build.sh
# @brief Compiles the sample programs and packs them with every UPX release.
# @details Runs inside the samples image: ./dev.sh samples sh samples/build.sh.
#          The results go to samples/out, with a MANIFEST that says what was
#          built, which combinations UPX refused and whether each result runs.
# @author Santiago Caicedo
# @date 2026-12-24
# @since 0.1.0
# @copyright Apache-2.0
set -eu

cd "$(dirname -- "$0")"
out=out
manifest=$out/MANIFEST
upx_versions='3.96 4.2.4 5.0.0 5.3.1'

# Prints an error and stops.
die() {
    echo "build.sh: $*" >&2
    exit 1
}

# Adds a line to the manifest: the sample, its state and a remark.
record() {
    printf '%-32s %-8s %s\n' "$1" "$2" "$3" >>"$manifest"
}

# Stops unless a sample runs and prints the line of its source.
check_runs() {
    case $1 in
        table-*) expected='the table adds up to 10' ;;
        *) expected='hello from tailjump' ;;
    esac
    output=$("$out/$1") || die "$1 does not run"
    [ "$output" = "$expected" ] || die "$1 prints something else: $output"
}

# Records a plain sample after checking that it runs.
add_plain() {
    check_runs "$1"
    record "$1" built "$2"
}

# Packs a sample with one UPX release; a refusal is recorded and is not an error.
pack() {
    packed=$1.upx-$2
    if log=$("/opt/upx/$2/upx" -qq -o "$out/$packed" "$out/$1" 2>&1); then
        check_runs "$packed"
        record "$packed" packed "upx $2"
    else
        rm -f "$out/$packed"
        reason=$(printf '%s\n' "$log" | sed -n 's/^upx: [^:]*: //p' | head -n 1)
        [ -n "$reason" ] || die "upx $2 failed on $1 without a reason: $log"
        record "$packed" refused "upx $2: $reason"
    fi
}

# Overwrites bytes of a file with zeros: file, offset and count.
zero() {
    dd if=/dev/zero of="$1" bs=1 seek="$2" count="$3" conv=notrunc 2>/dev/null
}

# Copies a sample and destroys the fields that locate its section table.
strip_section_table() {
    cp "$out/$1" "$out/$1.nosections"
    zero "$out/$1.nosections" 40 8 # e_shoff
    zero "$out/$1.nosections" 58 6 # e_shentsize, e_shnum, e_shstrndx
    add_plain "$1.nosections" 'section table fields set to zero'
}

[ -d /opt/upx ] || die 'run it with ./dev.sh samples sh samples/build.sh'
rm -rf "$out"
mkdir -p "$out"

nasm -f elf64 -o "$out/hello.o" src/hello.asm
ld -o "$out/hello-asm" "$out/hello.o"
rm "$out/hello.o"
add_plain hello-asm 'nasm, static, no libc'

cflags='-std=c11 -O2 -Wall -Wextra -Werror'
# shellcheck disable=SC2086 # the flags are separate words
{
    gcc $cflags -static -no-pie -o "$out/hello-static" src/hello.c
    gcc $cflags -static-pie -fPIE -o "$out/hello-static-pie" src/hello.c
    gcc $cflags -pie -fPIE -o "$out/hello-dynamic" src/hello.c
    gcc $cflags -static -no-pie -o "$out/table-static" src/table.c
}
add_plain hello-static 'C, static, fixed address'
add_plain hello-static-pie 'C, static, position independent'
add_plain hello-dynamic 'C, dynamically linked'
add_plain table-static 'C, static, large enough for every UPX release'

for sample in hello-asm hello-static hello-static-pie hello-dynamic table-static; do
    for version in $upx_versions; do
        pack "$sample" "$version"
    done
done

strip_section_table hello-static

cat "$manifest"
