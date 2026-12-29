#!/bin/sh
# @file build.sh
# @brief Compiles the sample programs, packs them with every UPX release and
#        tampers with the packed files.
# @details Runs inside the samples image: ./dev.sh samples sh samples/build.sh.
#          The results go to samples/out. Its MANIFEST has a line for each one,
#          with the name, the state and a remark. The states are:
#          plain      a program that is not packed;
#          lookalike  a program that is not packed and shares one sign with
#                     packed files;
#          mistaken   a program that is not packed and shares both signs;
#          packed     the output of UPX;
#          restubbed  the output of UPX compiled with another stub, from the
#                     changes in src/upx;
#          tampered   the output of UPX with an edit that hides it;
#          evasive    the output of UPX with an edit that removes one sign;
#          refused    UPX did not pack that program, so there is no file;
#          broken     UPX packed that library and it does not work any more, so it
#                     was not kept;
#          same       equal to another packed file, so it was not kept.
#          Every file that is kept was run and printed what its source says.
# @author Santiago Caicedo
# @date 2026-12-24
# @since 0.1.0
# @copyright Apache-2.0
set -eu

cd "$(dirname -- "$0")"
out=out
manifest=$out/MANIFEST
tools=/tmp/tailjump-tools
upx_versions='3.96 4.2.4 5.0.0 5.3.1'
# UPX 5.3.1 with a change in its source: see src/upx.
upx_changed='5.3.1+marks 5.3.1+constants 5.3.1+xor 5.3.1+order 5.3.1+all'
# Programs that the image already has, because they need another compiler.
others='hello-glibc-static hello-glibc-static-pie hello-glibc-dynamic table-glibc-static hello-rust-static hello-rust-static-pie hello-rust-dynamic hello-go-static hello-go-dynamic'
# Options of UPX. The first one is what it chooses by itself.
methods='default best lzma nrv2b nrv2d nrv2e'
# Edits that tamper knows, each applied alone. The last sample has all of them, in
# an order that does not erase what a later one looks for.
edits='mark-first mark-last mark-all sizes-zero sizes-random tail-zero append strings sections dilute'
all_edits='sizes-random strings tail-zero mark-all append sections'

# Prints an error and stops.
die() {
    echo "build.sh: $*" >&2
    exit 1
}

# Adds a line to the manifest: the sample, its state and a remark.
record() {
    printf '%-44s %-9s %s\n' "$1" "$2" "$3" >>"$manifest"
}

# Tells whether a sample runs and prints the line of its source. The reason why
# it does not is in $problem.
runs() {
    case $1 in
        table-*) expected='the table adds up to 10' ;;
        upx-*)
            # The version is between "upx-" and the first suffix that is a word.
            expected="upx $(printf '%s\n' "$1" | sed 's/^upx-\([0-9.]*[0-9]\).*/\1/')"
            ;;
        *) expected='hello from tailjump' ;;
    esac
    problem="$1 does not run"
    case $1 in
        library*) output=$({ "$tools/load" "$out/$1"; } 2>/dev/null) || return 1 ;;
        # Only the programs of UPX take the argument into account.
        *) output=$("$out/$1" --version) || return 1 ;;
    esac
    output=$(printf '%s\n' "$output" | head -n 1)
    problem="$1 prints something else: $output"
    [ "$output" = "$expected" ]
}

# Stops unless a sample runs.
check_runs() {
    runs "$1" || die "$problem"
}

# Overwrites bytes of a file with zeros: file, offset and count.
zero() {
    dd if=/dev/zero of="$1" bs=1 seek="$2" count="$3" conv=notrunc 2>/dev/null
}

# Records a program that is not packed, and two copies of it: one without
# symbols, and one whose section table cannot be located. The arguments are the
# program, its state and a remark.
add_program() {
    check_runs "$1"
    record "$1" "$2" "$3"

    strip -o "$out/$1.stripped" "$out/$1"
    check_runs "$1.stripped"
    record "$1.stripped" "$2" 'without symbols'

    cp "$out/$1" "$out/$1.nosections"
    zero "$out/$1.nosections" 40 8 # e_shoff
    zero "$out/$1.nosections" 58 6 # e_shentsize, e_shnum, e_shstrndx
    check_runs "$1.nosections"
    record "$1.nosections" "$2" 'section table fields set to zero'
}

# Runs a UPX release: its version, the arguments. What it wrote goes to $log,
# and why it refused to $reason, which is empty if it did not say.
run_upx() {
    upx=/opt/upx/$1/upx
    shift
    status=0
    log=$("$upx" "$@" 2>&1) || status=$?
    reason=$(printf '%s\n' "$log" | sed -n 's/^upx: [^:]*: //p' | head -n 1)
}

# Packs a program with one UPX release and one method. A refusal is recorded
# and is not an error. The result has the state in $made.
made=packed
pack() {
    packed=$1.upx-$2
    option=
    if [ "$3" != default ]; then
        packed=$packed-$3
        option=--$3
    fi
    run_upx "$2" -qq ${option:+"$option"} -o "$out/$packed" "$out/$1"
    if [ "$status" -ne 0 ] && [ -z "$reason" ]; then
        # A refusal has a reason. This is UPX that dies, which was seen once in
        # the CI and does not repeat. Above 128 it is a signal.
        echo "build.sh: upx $2 $3 died on $1 with status $status and no reason, trying again: $log" >&2
        rm -f "$out/$packed"
        run_upx "$2" -qq ${option:+"$option"} -o "$out/$packed" "$out/$1"
        [ "$status" -eq 0 ] || [ -n "$reason" ] ||
            die "upx $2 $3 died twice on $1, now with status $status and no reason: $log"
    fi
    if [ "$status" -ne 0 ]; then
        rm -f "$out/$packed"
        record "$packed" refused "upx $2 $3: $reason"
        return
    fi
    for other in "$out/$1.upx-$2" "$out/$1.upx-$2"-*; do
        if [ "$other" != "$out/$packed" ] && cmp -s "$other" "$out/$packed"; then
            rm "$out/$packed"
            record "$packed" same "upx $2 $3: equal to ${other#"$out/"}"
            return
        fi
    done
    # UPX supports the libraries of glibc, and some of its releases do not
    # start with the loader of musl. Programs always work.
    if ! runs "$packed"; then
        case $1 in
            library*) ;;
            *) die "$problem" ;;
        esac
        rm "$out/$packed"
        record "$packed" broken "upx $2 $3"
        return
    fi
    record "$packed" "$made" "upx $2 $3"
}

# Copies a packed file and applies edits to the copy: the packed file, a name
# for the result, its state and the edits.
tamper() {
    source=$1
    result=$1.$2
    state=$3
    shift 3
    cp "$out/$source" "$out/$result"
    "$tools/tamper" "$out/$result" "$@"
    check_runs "$result"
    record "$result" "$state" "$*"
}

[ -d /opt/upx ] || die 'run it with ./dev.sh samples sh samples/build.sh'
rm -rf "$out"
mkdir -p "$out" "$tools"

cflags='-std=c11 -O2 -Wall -Wextra -Werror'
static='-static -no-pie'
static_pie='-static-pie -fPIE'
dynamic='-pie -fPIE'
# One loadable segment for the headers, the code and the constants, which was
# the usual layout until 2018.
joined='-Wl,-z,noseparate-code'
in_constants='-DBLOB_SECTION=".rodata"'
# The linker puts this section before the rest of the code, so the entry point
# comes after the data, as in a packed file.
in_code='-DBLOB_SECTION=".text.unlikely"'
zeroed='-DZEROED=4194304'

# Compiles one C program: its name, its source and the options.
compile() {
    program=$1
    source=$2
    shift 2
    # shellcheck disable=SC2086 # the flags are separate words
    gcc $cflags -Wa,-I,"$tools" "$@" -o "$out/$program" "src/$source.c"
}

gcc -std=c11 -O2 -Wall -Wextra -Werror -o "$tools/tamper" src/tamper.c
gcc -std=c11 -O2 -Wall -Wextra -Werror -o "$tools/noise" src/noise.c
gcc -std=c11 -O2 -Wall -Wextra -Werror -o "$tools/load" src/load.c
gcc -std=c11 -O2 -Wall -Wextra -Werror -o "$tools/cipher" src/unpacking/cipher.c
"$tools/noise" 65536 >"$tools/noise.bin"

nasm -f elf64 -o "$tools/hello.o" src/hello.asm
nasm -f elf64 -o "$tools/bss.o" src/bss.asm
nasm -f elf64 -DBLOB -i "$tools/" -o "$tools/blob.o" src/bss.asm
ld -o "$out/hello-asm" "$tools/hello.o"
ld -N --no-warn-rwx-segments -o "$out/hello-asm-writable" "$tools/hello.o"
ld -o "$out/bss-asm" "$tools/bss.o"
ld -o "$out/blob-bss-asm" "$tools/blob.o"
# shellcheck disable=SC2086 # the flags are separate words
{
    compile hello-static hello $static
    compile hello-static-pie hello $static_pie
    compile hello-dynamic hello $dynamic
    compile table-static table $static
    compile table-static-pie table $static_pie
    compile table-dynamic table $dynamic
    compile freestanding freestanding $static -nostdlib
    compile freestanding-pie freestanding $static_pie -nostdlib
    compile library library -shared -fPIC
    compile bss-static blob $static $zeroed
    compile blob-static blob $static "$in_constants"
    compile blob-dynamic blob $dynamic "$in_constants"
    compile blob-bss-static blob $static "$in_constants" $zeroed
    compile blob-joined blob $static $joined "$in_constants"
    compile blob-joined-bss blob $static $joined "$in_constants" $zeroed
    compile blob-code blob $static "$in_code"
    compile blob-code-bss blob $static $joined "$in_code" $zeroed
}

# Programs whose behavior samples/run.sh compares with the emulator. They are not
# in the manifest, because they add nothing to what the others say about files.
mkdir "$out/conformance"
for program in strings errors stack calls process; do
    nasm -f elf64 -i src/ -o "$tools/$program.o" "src/$program.asm"
    ld -o "$out/conformance/$program" "$tools/$program.o"
    case $program in
        strings) expected=42 ;;
        *) expected=0 ;;
    esac
    code=0
    output=$("$out/conformance/$program" 2>/dev/null) || code=$?
    [ "$code" -eq "$expected" ] || die "$program ends with code $code, not $expected"
    case $program in
        # Its output is compared with that of the emulator, in samples/run.sh.
        calls) first='000 ffffffffffffffea' ;;
        process) first='000 0000000000000000' ;;
        *) first='hello from tailjump' ;;
    esac
    [ "$(printf '%s\n' "$output" | head -n 1)" = "$first" ] || die "$program prints $output"
done

# A program that generates code, at a fixed address and without one.
nasm -f elf64 -o "$tools/generates.o" src/generates.asm
ld -o "$out/conformance/generates" "$tools/generates.o"
ld -pie --no-dynamic-linker -o "$out/conformance/generates-pie" "$tools/generates.o"
for program in generates generates-pie; do
    output=$("$out/conformance/$program") || die "$program fails"
    [ "$output" = 'hello from tailjump' ] || die "$program prints $output"
done

# The stubs of the packer in testing/toypack. `cargo xtask matrix` packs with
# them (docs/toypack.md).
mkdir "$out/toypack"
for stub in layer loader; do
    nasm -f bin -i ../testing/toypack/stub/ -o "$out/toypack/$stub.bin" "../testing/toypack/stub/$stub.asm"
done

# The programs that find out whether they are emulated. `cargo xtask redpills`
# runs them here and in the emulator (docs/anti-emulation.md).
mkdir "$out/redpills"
for source in redpills/*.c; do
    program=${source#redpills/}
    # shellcheck disable=SC2086 # the flags are separate words
    gcc $cflags -D_GNU_SOURCE $static -o "$out/redpills/${program%.c}" "$source"
done

# The programs that unpack themselves, for the unpacking engine
# (docs/unpacking.md). Next to each one there is the program that it hides, as it
# has to be in memory, and a list with its address and its entry point.
mkdir "$out/unpacking"
hidden=$tools/unpacking
mkdir "$hidden"

# Assembles a flat binary: its name, its source and options for nasm.
flat() {
    name=$1
    source=$2
    shift 2
    nasm -f bin "$@" -o "$hidden/$name" "src/unpacking/$source.asm"
}

# Encrypts a flat binary: its name and the key.
encrypt() {
    "$tools/cipher" "$2" <"$hidden/$1" >"$hidden/$1.encrypted"
}

# Links a program with one segment that can be written and executed, checks it and
# notes what it hides: its name, its source, the hidden program, the address of
# that program or "oep" if it starts at the entry point, and options for nasm.
add_unpacking() {
    name=$1
    source=$2
    program=$3
    address=$4
    shift 4
    nasm -f elf64 "$@" -o "$tools/$name.o" "src/unpacking/$source.asm"
    ld -N --no-warn-rwx-segments --section-start=.target=0x500000 \
        -o "$out/unpacking/$name" "$tools/$name.o"
    code=0
    output=$("$out/unpacking/$name") || code=$?
    [ "$code" -eq 0 ] || die "$name ends with code $code"
    [ "$output" = 'hello from tailjump' ] || die "$name prints $output"
    oep=$(nm "$out/unpacking/$name" | sed -n 's/^\([0-9a-f]*\) . oep$/0x\1/p')
    [ -n "$oep" ] || die "$name has no symbol oep"
    [ "$address" != oep ] || address=$oep
    cp "$hidden/$program" "$out/unpacking/$name.program"
    printf 'program %s\noep %s\n' "$address" "$oep" >"$out/unpacking/$name.facts"
}

flat payload payload
flat generator generator
encrypt payload 0x21
encrypt generator 0x22
next() {
    printf '%s"%s/%s.encrypted"' -DNEXT= "$hidden" "$1"
}
add_unpacking one-layer xor payload oep "$(next payload)" -DKEY=0x21 -DOEP_OFFSET=0
add_unpacking generates-code xor generator oep "$(next generator)" -DKEY=0x22 -DOEP_OFFSET=0
# Each layer has the next one at its end.
flat inner xor "$(next payload)" -DKEY=0x21
encrypt inner 0x33
offset=$(($(stat -c %s "$hidden/inner") - $(stat -c %s "$hidden/payload")))
add_unpacking two-layers xor payload oep "$(next inner)" -DKEY=0x33 -DOEP_OFFSET="$offset"
# The middle one does not jump.
flat middle xor "$(next inner)" -DKEY=0x33 -DFALL
encrypt middle 0x44
offset=$(($(stat -c %s "$hidden/middle") - $(stat -c %s "$hidden/payload")))
add_unpacking three-layers xor payload oep "$(next middle)" -DKEY=0x44 -DOEP_OFFSET="$offset"
add_unpacking decoy decoy payload oep "$(next payload)" -DKEY=0x21
add_unpacking trampoline trampoline payload oep "$(next payload)" -DKEY=0x21
add_unpacking moved moved payload oep "$(next payload)" -DKEY=0x21

# The program of this one is a whole ELF file, cut where its segment ends.
nasm -f elf64 -o "$tools/original.o" src/unpacking/original.asm
ld -s -z noseparate-code -Ttext-segment=0x500000 -o "$hidden/original.whole" "$tools/original.o"
size=$(readelf -lW "$hidden/original.whole" | awk '$1 == "LOAD" { print $5 }')
entry=$(readelf -hW "$hidden/original.whole" | sed -n 's/.*Entry point address: *//p')
head -c "$((size))" "$hidden/original.whole" >"$hidden/original"
encrypt original 0x55
add_unpacking upx-shape upx-shape original 0x500000 "$(next original)" -DKEY=0x55 -DOEP="$entry"

# What a C program needs of its library, packed too. A version of UPX that finds
# a file too small for it is given the option that ignores it.
for origin in libc clock float; do
    # shellcheck disable=SC2086 # the flags are separate words
    {
        compile "conformance/$origin-static" "$origin" $static
        compile "conformance/$origin-static-pie" "$origin" $static_pie
    }
    for variant in "$origin-static" "$origin-static-pie"; do
        for version in $upx_versions; do
            packed=$out/conformance/$variant.upx-$version
            "/opt/upx/$version/upx" -qqq -o "$packed" "$out/conformance/$variant" 2>/dev/null ||
                "/opt/upx/$version/upx" -qqq --force -o "$packed" "$out/conformance/$variant" ||
                die "upx $version does not pack $variant"
        done
    done
done

# Bare code, for tailjump run --raw and samples/raw.sh. The one that connects is
# never executed here.
mkdir "$out/raw"
for name in write read connect; do
    nasm -f bin -o "$out/raw/$name.bin" "src/shellcode/$name.asm"
done
# The program of the other layers, encrypted, after the code that decrypts it.
nasm -f bin "$(next payload)" -DKEY=0x21 -o "$out/raw/encoded.bin" src/unpacking/xor.asm
cp "$hidden/payload" "$out/raw/encoded.program"
for name in write read encoded; do
    nasm -f elf64 -DCODE="\"$out/raw/$name.bin\"" -o "$tools/raw-$name.o" src/shellcode/program.asm
    ld -N --no-warn-rwx-segments -o "$tools/raw-$name" "$tools/raw-$name.o"
    expected='hello from tailjump'
    [ "$name" != read ] || expected=
    output=$("$tools/raw-$name") || die "the shellcode $name fails"
    [ "$output" = "$expected" ] || die "the shellcode $name prints $output"
done

add_program hello-asm plain 'nasm, static, no libc'
add_program hello-asm-writable plain 'nasm, static, one segment that is writable and executable'
add_program bss-asm lookalike 'nasm, static, a segment without contents in the file'
add_program hello-static plain 'C, static, fixed address'
add_program hello-static-pie plain 'C, static, position independent'
add_program hello-dynamic plain 'C, dynamically linked'
add_program table-static plain 'C, static, large enough for every UPX release'
add_program table-static-pie plain 'C, static, position independent, large'
add_program table-dynamic plain 'C, dynamically linked, large'
add_program freestanding plain 'C, static, no libc'
add_program freestanding-pie plain 'C, static, position independent, no libc'
add_program library plain 'C, shared library'
add_program bss-static plain 'C, static, 4 MiB of zeroed memory'
add_program blob-static plain 'C, static, 64 KiB of noise in the constants'
add_program blob-dynamic plain 'C, dynamically linked, noise in the constants'
add_program blob-bss-static plain 'C, static, noise in the constants and zeroed memory'
add_program blob-joined lookalike 'C, static, noise in the segment of the code'
add_program blob-joined-bss lookalike 'C, static, noise in the segment of the code and zeroed memory'
add_program blob-code lookalike 'C, static, noise in the code before the entry point'
add_program blob-code-bss lookalike 'C, static, noise in the code before the entry point and zeroed memory'
add_program blob-bss-asm mistaken 'nasm, static, noise in the code and a segment without contents'

for program in $others; do
    cp "/opt/programs/$program" "$out/$program"
done
add_program hello-glibc-static plain 'C, static, glibc'
add_program hello-glibc-static-pie plain 'C, static, position independent, glibc'
add_program hello-glibc-dynamic plain 'C, dynamically linked, glibc'
add_program table-glibc-static plain 'C, static, glibc, large'
add_program hello-rust-static plain 'Rust, static, glibc'
add_program hello-rust-static-pie plain 'Rust, static, position independent, glibc'
add_program hello-rust-dynamic plain 'Rust, dynamically linked, glibc'
add_program hello-go-static plain 'Go, static'
add_program hello-go-dynamic plain 'Go, position independent, with a dynamic linker'

# The dynamic linkers of the samples, for whoever runs them in another image or
# gives them to tailjump.
mkdir "$out/linkers"
cp -L /lib/ld-musl-x86_64.so.1 /lib64/ld-linux-x86-64.so.2 "$out/linkers/"
# What loads a library and calls it, for the same reason.
cp "$tools/load" "$out/linkers/"

# The releases of UPX are packed with UPX. They are the only programs here that
# were not written for this repository, and the image already has them.
for version in $upx_versions; do
    cp "/opt/upx/$version/upx" "$out/upx-$version"
    check_runs "upx-$version"
    record "upx-$version" packed "the program of upx $version, packed by its authors"
done
# Unpacked, it carries the marks of UPX and the compressed code of its stubs.
"/opt/upx/$version/upx" -qq -d -o "$out/upx-$version.unpacked" "$out/upx-$version" >/dev/null
check_runs "upx-$version.unpacked"
record "upx-$version.unpacked" lookalike "the program of upx $version, unpacked"

for program in hello-asm hello-static hello-static-pie hello-dynamic \
    table-static table-static-pie table-dynamic freestanding freestanding-pie library \
    bss-static blob-static blob-joined-bss; do
    for version in $upx_versions; do
        for method in $methods; do
            pack "$program" "$version" "$method"
        done
    done
done

# These are large, and two methods are enough.
for program in $others; do
    for version in $upx_versions; do
        for method in default lzma; do
            pack "$program" "$version" "$method"
        done
    done
done

made=restubbed
for program in hello-static hello-static-pie hello-dynamic table-static table-static-pie \
    table-dynamic hello-go-static; do
    for version in $upx_changed; do
        for method in default lzma; do
            pack "$program" "$version" "$method"
        done
    done
done

for program in hello-asm hello-static-pie hello-dynamic table-static freestanding; do
    for version in $upx_versions; do
        packed=$program.upx-$version
        [ -f "$out/$packed" ] || continue
        for edit in $edits; do
            tamper "$packed" "$edit" tampered "$edit"
        done
        # shellcheck disable=SC2086 # the edits are separate words
        tamper "$packed" all-edits tampered $all_edits
        # With contents of its own, the reserved segment is like any other.
        tamper "$packed" contents evasive contents
        # shellcheck disable=SC2086
        tamper "$packed" all-and-contents evasive $all_edits dilute contents
        [ -f "$out/$packed-lzma" ] || continue
        # shellcheck disable=SC2086
        tamper "$packed-lzma" all-edits tampered $all_edits
    done
done

cat "$manifest"
