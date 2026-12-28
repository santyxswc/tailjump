#!/bin/sh
# @file e2e.sh
# @brief Runs tailjump info on every sample and checks what it reports.
# @details Runs inside the stable image, after samples/build.sh and
#          cargo build --release -p tailjump-cli: ./dev.sh sh samples/e2e.sh.
#          TAILJUMP names another binary to test.
# @author Santiago Caicedo
# @date 2026-12-24
# @since 0.1.0
# @copyright Apache-2.0
set -eu

cd "$(dirname -- "$0")/.."
tailjump=${TAILJUMP:-${CARGO_TARGET_DIR:-target}/release/tailjump}
out=samples/out
manifest=$out/MANIFEST
failures=0

# Prints an error and stops.
die() {
    echo "e2e.sh: $*" >&2
    exit 1
}

# Reports a failed check and goes on: the sample and what was expected.
fail() {
    echo "FAIL $1: expected $2" >&2
    failures=$((failures + 1))
}

# Prints the names of the findings in one list of $report, separated by commas.
# The report is indented by two spaces for each level, so a list of the first
# level goes from its name to a bracket after two spaces.
kinds() {
    printf '%s\n' "$report" | awk -v list="  \"$1\": [" '
        $0 == list { inside = 1; next }
        $0 == "  ]," || $0 == "  ]" { inside = 0 }
        inside && $1 == "\"kind\":" {
            gsub(/[",]/, "", $2)
            names = names (names == "" ? "" : ",") $2
        }
        END { print names == "" ? "-" : names }'
}

# Tells whether a name is in a list separated by commas.
has() {
    case ",$1," in
        *",$2,"*) return 0 ;;
        *) return 1 ;;
    esac
}

# Checks the exit code of tailjump info: the expected code and the file.
expect_exit() {
    code=0
    "$tailjump" info "$2" >/dev/null 2>&1 || code=$?
    [ "$code" -eq "$1" ] || fail "$2" "exit code $1, got $code"
}

# Prints a field of $report that holds a string, or nothing. The arguments are
# its name and the level where it is, counted from 1.
field() {
    printf '%s\n' "$report" |
        sed -n "s/^ \{$(($2 * 2))\}\"$1\": \"\([^\"]*\)\",\{0,1\}\$/\1/p"
}

# Gives the version that a UPX release writes in its files: 4.2.4 is 4.24.
written_version() {
    case $1 in
        *.*.*) printf '%s\n' "${1%.*}${1##*.}" ;;
        *) printf '%s\n' "$1" ;;
    esac
}

# Prints the UPX release of a packed sample, from its name.
release() {
    printf '%s\n' "$1" | sed 's/^\(.*\.\)\{0,1\}upx-\([0-9.]*[0-9]\).*/\2/'
}

# Describes one sample and checks the report. The arguments are the sample and
# its state in the manifest. Sets $answer to what the report says about packing.
check() {
    code=0
    answer=none
    report=$("$tailjump" info --format json "$out/$1") || code=$?
    if [ "$code" -ne 0 ]; then
        fail "$1" "exit code 0, got $code"
        return
    fi
    verdict=$(field result 2)
    answer=$(field verdict 2)
    interpreter=$(printf '%s\n' "$report" | sed -n 's/^  "interpreter": \(.*\),$/\1/p')
    anomalies=$(kinds anomalies)
    indicators=$(kinds indicators)

    # The samples run, as samples/build.sh checked.
    [ "$verdict" = runs ] || fail "$1" "verdict runs, got $verdict"
    # What samples/build.sh says about the states explains these answers. For
    # a mistaken sample the wrong answer is the expected one: it is a known
    # limit, and this fails when the limit is gone.
    case $2 in
        plain) expected=not_packed ;;
        lookalike | evasive) expected=inconclusive ;;
        packed | restubbed | tampered | mistaken) expected=packed ;;
    esac
    [ "$answer" = "$expected" ] || fail "$1" "packing $expected, got $answer"
    if [ "$2" = packed ]; then
        has "$indicators" upx_magic || fail "$1" 'indicator upx_magic'
        has "$indicators" no_section_table || fail "$1" 'indicator no_section_table'
        expected=$(written_version "$(release "$1")")
        [ "$(field packer 3) $(field version 3)" = "UPX $expected" ] ||
            fail "$1" "attribution to UPX $expected"
    fi
    case $1 in
        *.all-edits | *.all-and-contents | *+marks* | *+all*)
            # Without its marks the file cannot be attributed.
            if has "$indicators" upx_magic || [ -n "$(field packer 3)" ]; then
                fail "$1" 'no mark of UPX'
            fi
            ;;
        *.nosections)
            has "$anomalies" no_section_table || fail "$1" 'anomaly no_section_table'
            ;;
        hello-dynamic)
            [ "$interpreter" = '"/lib/ld-musl-x86_64.so.1"' ] ||
                fail "$1" "the interpreter of musl, got $interpreter"
            ;;
        hello-asm | hello-static | hello-static-pie | table-static)
            [ "$interpreter" = null ] || fail "$1" "no interpreter, got $interpreter"
            if has "$anomalies" no_section_table; then
                fail "$1" 'a section table'
            fi
            ;;
    esac
}

# Prints how many samples of a state got an answer: the state and the answer.
count() {
    printf '%s' "$answers" | grep -c "^$1 $2\$" || true
}

# Describes the programs of this image, which nobody packed, and fails if one is
# reported as packed. What is not an ELF file is refused and does not count.
check_installed() {
    installed=0
    unsure=0
    for program in /usr/bin/* /usr/sbin/* /usr/local/bin/*; do
        if [ ! -f "$program" ] || [ -L "$program" ]; then
            continue
        fi
        report=$("$tailjump" info --format json "$program" 2>/dev/null) || continue
        installed=$((installed + 1))
        case $(field verdict 2) in
            packed) fail "$program" 'an installed program that is not packed' ;;
            inconclusive)
                unsure=$((unsure + 1))
                echo "inconclusive: $program"
                ;;
        esac
    done
    [ "$installed" -gt 100 ] || fail "$installed programs" 'more than 100 in this image'
    echo "installed programs: $installed, none packed, $unsure inconclusive"
}

[ -x "$tailjump" ] || die "$tailjump is missing, build it first"
[ -f "$manifest" ] || die "$manifest is missing, run samples/build.sh first"

answers=
while read -r sample state _; do
    case $state in
        refused | broken | same) continue ;;
        plain | lookalike | mistaken | packed | restubbed | tampered | evasive) ;;
        *) die "unknown state $state in $manifest" ;;
    esac
    check "$sample" "$state"
    answers="$answers$state $answer
"
done <"$manifest"

printf '%-10s %6s %12s %10s\n' state packed inconclusive not_packed
for state in packed restubbed tampered evasive plain lookalike mistaken; do
    printf '%-10s %6s %12s %10s\n' "$state" "$(count "$state" packed)" \
        "$(count "$state" inconclusive)" "$(count "$state" not_packed)"
done

# An empty or partial manifest must not pass.
for expected in 'plain not_packed 72' 'restubbed packed 70' 'lookalike inconclusive 16' 'mistaken packed 3'; do
    # shellcheck disable=SC2086 # three words
    set -- $expected
    [ "$(count "$1" "$2")" -eq "$3" ] || fail "$manifest" "$3 samples in the state $1"
done
# Some releases refuse the small samples, but this one is there for all of them.
for version in 3.96 4.2.4 5.0.0 5.3.1; do
    for name in table-static.upx-$version table-static.upx-$version-lzma \
        table-static.upx-$version-nrv2b table-static.upx-$version-nrv2d upx-$version; do
        grep -q "^$name  *packed " "$manifest" || fail "$manifest" "$name, packed"
    done
    for edit in mark-first mark-last mark-all sizes-zero sizes-random tail-zero \
        append strings sections dilute all-edits; do
        grep -q "^table-static\.upx-$version\.$edit  *tampered " "$manifest" ||
            fail "$manifest" "table-static packed with upx $version, with the edit $edit"
    done
done

# These are packed by all the releases too.
for version in 3.96 4.2.4 5.0.0 5.3.1; do
    for name in hello-go-static hello-rust-static hello-rust-dynamic hello-glibc-static; do
        grep -q "^$name\.upx-$version  *packed " "$manifest" ||
            fail "$manifest" "$name, packed with upx $version"
    done
done

check_installed

expect_exit 3 samples/build.sh
expect_exit 1 "$out/missing"

[ "$failures" -eq 0 ] || die "$failures checks failed"
echo "all checks passed: $(printf '%s' "$answers" | grep -c .) samples"
