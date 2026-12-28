#!/bin/sh
# @file disasm.sh
# @brief Checks that tailjump disasm agrees with objdump on every sample.
# @details Runs inside the stable image, after samples/build.sh and
#          cargo build --release -p tailjump-cli: ./dev.sh sh samples/disasm.sh.
#          Both tools disassemble the same bytes: those of each executable
#          mapping. samples/disasm.awk compares the listings.
#          docs/disassembly.md explains the method and every category.
#          TAILJUMP names another binary to test. With --operands DIR, the
#          operands that differ and the disagreements are left in DIR.
# @author Santiago Caicedo
# @date 2026-12-25
# @since 0.2.0
# @copyright Apache-2.0
set -eu

cd "$(dirname -- "$0")/.."
# Ranges of characters and the messages of objdump do not depend on the machine.
export LC_ALL=C
tailjump=${TAILJUMP:-${CARGO_TARGET_DIR:-target}/release/tailjump}
out=samples/out
manifest=$out/MANIFEST
tab=$(printf '\t')
failures=0
# The programs of UPX are the same bytes in every build, so what they give is
# asserted exactly. The other samples depend on the compiler.
fixed='upx-3.96 upx-4.2.4 upx-5.0.0 upx-5.3.1 upx-5.3.1.unpacked'
fixed_exceptions='apx_rex2=1812 bad_length=25159 control_register=36 evex_bad=10 evex_new_bits=92 evex_unknown=4 fwait=301 lock=3557 mpx=33 near_branch_66=30 prefetch_hint=25 prefix_alone=121 rex_alone=35235 segment_register=1873 vex_after_prefix=20 x87_undocumented=709'
# Disagreements about EVEX encodings that no rule decides, in all the samples.
most_unknown=20

# Prints an error and stops.
die() {
    echo "disasm.sh: $*" >&2
    exit 1
}

# Reports a failed check and goes on.
fail() {
    echo "FAIL $*" >&2
    failures=$((failures + 1))
}

# Prints the ranges that tailjump disassembled, one in each line: the first
# address as a number and an increment, the end, and where the mapping starts,
# how many bytes it has from the file and their offset. A skipped run ends a
# range.
ranges() {
    awk '
        function range(end) { if (start != "") print start, plus, end, base, size, offset }
        /^memory / {
            range(last)
            split($2, ends, "-")
            start = base = ends[1]; plus = 0; last = ends[2]
            sub(/,$/, "", last)
            size = 0; offset = 0
            if ($5 == "bytes") { size = $4; offset = $8 }
        }
        /^  0x[0-9a-f]+  \.\.\. / { range($1); start = $1; plus = $3 }
        END { range(last) }' "$1"
}

# Disassembles with objdump what tailjump did: the sample and its listing.
disassemble() {
    ranges "$2" | while read -r start plus end base size offset; do
        start=$((start + plus))
        end=$((end))
        [ "$start" -lt "$end" ] || continue
        # Bytes of the file that are left from here on. The rest are zeros.
        left=$((base + size - start))
        [ "$left" -gt 0 ] || left=0
        [ "$left" -le $((end - start)) ] || left=$((end - start))
        {
            tail -c +$((offset + start - base + 1)) "$1" | head -c "$left"
            head -c $((end - start - left)) /dev/zero
        } >"$work/bytes"
        objdump -D -z -b binary -m i386:x86-64 -M intel --insn-width=15 \
            --adjust-vma="$start" "$work/bytes"
    done
}

# Fails if tailjump skipped as zeros something that is not: the sample and its
# listing. These bytes are in neither of the listings that are compared.
check_skipped() {
    awk '
        /^memory / {
            split($2, ends, "-")
            size = 0; offset = 0
            if ($5 == "bytes") { size = $4; offset = $8 }
        }
        /^  0x[0-9a-f]+  \.\.\. [0-9]+ bytes of zeros skipped$/ { print $1, $3, ends[1], size, offset }
    ' "$2" | while read -r start count base size offset; do
        # Those that come from the file. The kernel clears the others.
        left=$((base + size - start))
        [ "$left" -le "$count" ] || left=$count
        [ "$left" -gt 0 ] || continue
        other=$(tail -c +$((offset + start - base + 1)) "$1" | head -c "$left" | tr -d '\000' | wc -c)
        [ "$other" -eq 0 ] || echo "$start: $other of $count skipped bytes are not zero"
    done
}

# Tells whether a sample has a section table that objdump can use.
has_sections() {
    objdump -h "$1" 2>/dev/null | grep -q ' \.text '
}

# Compares one sample. The arguments are its name and its state.
compare() {
    code=0
    "$tailjump" disasm "$out/$1" >"$work/ours" || code=$?
    if [ "$code" -ne 0 ]; then
        fail "$1: exit code 0 expected, got $code"
        return
    fi
    check_skipped "$out/$1" "$work/ours" >"$work/skipped"
    [ ! -s "$work/skipped" ] || fail "$1: $(head -n 1 "$work/skipped")"
    disassemble "$out/$1" "$work/ours" >"$work/theirs"
    awk -v sample="$1" -v operands="$operands" -f samples/disasm.awk "$work/ours" "$work/theirs" |
        sed "s/^/$2$tab$1$tab/" >>"$work/records"
    if has_sections "$out/$1"; then
        bias=$(sed -n 's/^load bias  *\(0x[0-9a-f]*\) .*/\1/p' "$work/ours")
        objdump -d -z -M intel --insn-width=15 --adjust-vma="$bias" "$out/$1" >"$work/theirs"
        awk -v sample="$1" -v sections=1 -f samples/disasm.awk "$work/ours" "$work/theirs" |
            sed "s/^/$2$tab$1$tab/" >>"$work/records"
    fi
}

# Prints the exceptions of the samples that are the same in every build.
exceptions_of_fixed() {
    awk -F'\t' -v names="$fixed" '
        BEGIN { n = split(names, list, " "); for (i = 1; i <= n; i++) wanted[list[i]] = 1 }
        $3 == "exception" && $2 in wanted { count[$4] += $5 }
        END { for (name in count) print name "=" count[name] }' "$work/records" | sort | tr '\n' ' ' | sed 's/ $//'
}

[ -x "$tailjump" ] || die "$tailjump is missing, build it first"
[ -f "$manifest" ] || die "$manifest is missing, run samples/build.sh first"
operands=
keep=
if [ "${1:-}" = --operands ]; then
    [ $# -eq 2 ] || die 'usage: disasm.sh [--operands DIR]'
    operands=1
    keep=$2
elif [ $# -gt 0 ]; then
    die 'usage: disasm.sh [--operands DIR]'
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
trap 'exit 1' HUP INT TERM
: >"$work/records"

files=0
while read -r sample state _; do
    case $state in
        refused | broken | same) continue ;;
    esac
    # Packed, the programs of other compilers are megabytes of compressed data
    # around the stubs that the other samples have.
    case $sample in
        hello-go-*.upx-* | hello-rust-*.upx-* | *-glibc-*.upx-*) continue ;;
    esac
    compare "$sample" "$state"
    files=$((files + 1))
done <"$manifest"
[ -z "$keep" ] || cp "$work/records" "$keep/disasm-records.tsv"

objdump --version | head -n 1
awk -F'\t' '
    $3 == "count" { total[$1, $4] += $5; all[$4] += $5; if (!(($1, $2) in seen)) { seen[$1, $2] = 1; files[$1]++; every++ } }
    $3 == "exception" { total[$1, "exceptions"] += $5; all["exceptions"] += $5 }
    function row(name, count, at) {
        printf "%-10s %5d %12d %13d %10d %11d %8.1f%%\n", name, count, value(at, "common"), \
            value(at, "exceptions"), value(at, "compared"), value(at, "marked"), \
            100 * value(at, "same_operands") / value(at, "compared")
    }
    function value(at, name) { return at == "" ? all[name] : total[at, name] }
    END {
        printf "%-10s %5s %12s %13s %10s %11s %9s\n", "state", "files", "same address", \
            "disagreements", "same name", "unsupported", "operands"
        n = split("plain lookalike mistaken packed restubbed tampered evasive", states, " ")
        for (i = 1; i <= n; i++) row(states[i], files[states[i]], states[i])
        row("all", every, "")
        printf "\nobjdump -d on the samples with sections: %d of %d lines are in our listing, %d differ, %d start elsewhere\n", \
            all["section_same"], all["section_lines"], all["section_other"], all["section_missing"]
    }' "$work/records"

echo
echo 'disagreements by category'
awk -F'\t' '$3 == "exception" { count[$4] += $5 } END { for (name in count) printf "%8d  %s\n", count[name], name }' \
    "$work/records" | sort -rn

echo
echo 'instructions that direct branches reach from the entry point'
for group in plain packed; do
    awk -F'\t' -v group="$group" '
        $1 != group { next }
        $3 == "count" && $4 == "reached" { reached += $5 }
        $3 == "count" && $4 == "reached_marked" { marked += $5 }
        $3 == "unsupported" { count[$5] += $6 }
        END {
            printf "%s: %d, of which the emulator supports %.2f%%\n", group, reached, 100 * (reached - marked) / reached
            for (name in count) printf "%8d  %s\n", count[name], name | "sort -k1,1nr -k2"
        }' "$work/records"
done
echo

# Every disagreement has a name, and none is where the program executes.
grep "$tab\(unnamed\|reached\)$tab.* " "$work/records" | grep -v "${tab}unsupported$tab" >"$work/bad" || true
if [ -s "$work/bad" ]; then
    head -n 20 "$work/bad" >&2
    fail "$(wc -l <"$work/bad") disagreements without a category, or in code that the entry point reaches"
fi
# Compiled code has none at all. In hello-asm-writable the text of the program
# is in the same mapping as its code. The linkers of Go and Rust leave the headers
# or the end of the constants in the first page of the code.
odd=$(awk -F'\t' '$1 == "plain" && $3 == "exception" && $2 !~ /^hello-(asm-writable|go-|rust-)/ { print $2 }' "$work/records" | sort -u | tr '\n' ' ')
[ -z "$odd" ] || fail "disagreements in plain programs: $odd"
unknown=$(awk -F'\t' '$3 == "exception" && $4 == "evex_unknown" { n += $5 } END { print n + 0 }' "$work/records")
[ "$unknown" -le "$most_unknown" ] || fail "$unknown unknown EVEX encodings, more than $most_unknown"
found=$(exceptions_of_fixed)
[ "$found" = "$fixed_exceptions" ] || fail "the programs of UPX give $found"
# An empty or partial comparison must not pass.
[ "$files" -ge 580 ] || fail "only $files samples"
common=$(awk -F'\t' '$3 == "count" && $4 == "common" { n += $5 } END { print n + 0 }' "$work/records")
[ "$common" -gt 4000000 ] || fail "only $common lines compared"

[ "$failures" -eq 0 ] || die "$failures checks failed"
echo "all checks passed: $files samples"
