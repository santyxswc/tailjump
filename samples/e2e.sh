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

# Describes one sample, checks the report and prints a row of the table. The
# arguments are the sample and its state in the manifest.
check() {
    code=0
    report=$("$tailjump" info --format json "$out/$1") || code=$?
    if [ "$code" -ne 0 ]; then
        fail "$1" "exit code 0, got $code"
        return
    fi
    verdict=$(printf '%s\n' "$report" | sed -n 's/^    "result": "\([a-z_]*\)",$/\1/p')
    interpreter=$(printf '%s\n' "$report" | sed -n 's/^  "interpreter": \(.*\),$/\1/p')
    anomalies=$(kinds anomalies)
    indicators=$(kinds indicators)
    printf '%-28s %-8s %s\n' "$1" "$verdict" "$indicators"

    # The samples run, as samples/build.sh checked.
    [ "$verdict" = runs ] || fail "$1" "verdict runs, got $verdict"
    if [ "$2" = packed ]; then
        has "$indicators" upx_magic || fail "$1" 'indicator upx_magic'
        has "$indicators" no_section_table || fail "$1" 'indicator no_section_table'
    elif has "$indicators" upx_magic; then
        fail "$1" 'no indicator upx_magic'
    fi
    case $1 in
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

[ -x "$tailjump" ] || die "$tailjump is missing, build it first"
[ -f "$manifest" ] || die "$manifest is missing, run samples/build.sh first"

printf '%-28s %-8s %s\n' sample verdict indicators
plain=0
packed=0
while read -r sample state _; do
    case $state in
        refused) continue ;;
        packed) packed=$((packed + 1)) ;;
        built) plain=$((plain + 1)) ;;
        *) die "unknown state $state in $manifest" ;;
    esac
    check "$sample" "$state"
done <"$manifest"
# An empty or partial manifest must not pass.
[ "$plain" -eq 6 ] || fail "$manifest" "6 plain samples, got $plain"
# Some releases refuse the small samples, but this one is there for all of them.
for version in 3.96 4.2.4 5.0.0 5.3.1; do
    grep -q "^table-static\.upx-$version  *packed " "$manifest" ||
        fail "$manifest" "table-static packed with upx $version"
done

expect_exit 3 samples/build.sh
expect_exit 1 "$out/missing"

[ "$failures" -eq 0 ] || die "$failures checks failed"
echo "all checks passed: $plain plain and $packed packed samples"
