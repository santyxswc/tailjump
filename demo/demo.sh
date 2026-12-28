#!/bin/sh
# @file demo.sh
# @brief Two short sessions with tailjump that print each command and what it
#        says.
# @details usage: demo.sh unpack | yara
#          `unpack` shows that a packed program that `upx -d` refuses gets back
#          the bytes that it had. Its output is demo/unpack.txt, and the CI fails
#          if it changes. `yara` shows a rule that only matches the unpacked
#          program. Its output is demo/yara.txt. It needs YARA, which only the
#          image `compare` has.
#          TAILJUMP is the absolute path of the program, for an image that does
#          not see target/.
#          demo/README.md says how to run them.
# @author Santiago Caicedo
# @date 2026-12-28
# @since 1.0.0
# @copyright Apache-2.0
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
samples=$root/samples/out

# Prints an error and stops.
die() {
    echo "demo.sh: $*" >&2
    exit 1
}

# Gives a program a short name.
tool() {
    [ -x "$2" ] || die "$2 is missing, demo/README.md says how to make it"
    ln -s "$2" "$work/bin/$1"
}

# Copies a sample here with a short name.
sample() {
    [ -f "$samples/$2" ] || die "$2 is missing, demo/README.md says how to make it"
    cp "$samples/$2" "$1"
}

# Prints a comment.
say() {
    printf '\n# %s\n' "$*"
}

# Prints a command and runs it. It has to work.
shows() {
    printf '$ %s\n' "$*"
    "$@" 2>&1 || die "it had to work: $*"
}

# Prints a hash of the bytes of each segment that is loaded. The header says
# where the section table was, which is never in memory, so readelf complains.
segments() {
    readelf --program-headers --wide "$1" 2>/dev/null |
        while read -r type offset address _ size _; do
            [ "$type" = LOAD ] || continue
            hash=$(tail -c "+$((offset + 1))" "$1" | head -c "$((size))" | sha256sum | cut -c1-32)
            echo "$address  $((size)) bytes  $hash"
        done
}

# The first session.
unpack() {
    # The release of UPX that packed the sample. Its authors distribute it as a
    # static program, and samples/build.sh copies it.
    tool upx "$samples/upx-5.3.1"
    sample packed table-static.upx-5.3.1.all-edits
    sample before table-static

    say 'A program packed with UPX 5.3.1, whose headers were edited afterwards.'
    printf '$ upx -d -o by-upx packed\n'
    if upx -d -o by-upx packed 2>&1; then
        die 'upx had to refuse it'
    fi

    say 'tailjump runs it in its emulator until the original program starts.'
    shows tailjump unpack packed -o unpacked

    say 'The bytes of its segments, and those of the program before it was packed.'
    shows segments unpacked
    shows segments before
    [ -n "$(segments before)" ] || die 'there are no segments'
    [ "$(segments unpacked)" = "$(segments before)" ] || die 'the segments are not the same'

    say 'It is a program again. This also runs in the emulator.'
    shows tailjump run unpacked
}

# The second session.
yara_rule() {
    if command -v yr >/dev/null; then
        scan='yr scan'
    elif command -v yara >/dev/null; then
        scan=yara
    else
        die 'there is no yara and no yr in this image'
    fi
    sample packed table-static.upx-5.3.1.all-edits
    cp "$root/demo/table.yar" .

    say 'A rule for a text that the program prints.'
    shows cat table.yar

    say 'The packed file has it compressed. The rule finds nothing.'
    # shellcheck disable=SC2086 # the subcommand of yr is a word of its own
    shows $scan table.yar packed | tee found
    if grep -q '^prints_the_sum' found; then
        die 'the rule had to find nothing'
    fi

    say 'The unpacked one has it.'
    shows tailjump unpack packed -o unpacked | head -n 1
    # shellcheck disable=SC2086
    shows $scan table.yar unpacked | tee found
    grep -q '^prints_the_sum' found || die 'the rule had to find the text'
}

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/bin"
PATH=$work/bin:$PATH
cd "$work"
tool tailjump "${TAILJUMP:-$root/target/release/tailjump}"

case ${1:-} in
    unpack) unpack ;;
    yara) yara_rule ;;
    *) die 'usage: demo.sh unpack | yara' ;;
esac
