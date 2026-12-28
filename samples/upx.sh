#!/bin/sh
# @file upx.sh
# @brief Unpacks every packed sample with UPX itself, to compare with tailjump.
# @details Runs inside the samples image, after samples/build.sh:
#          ./dev.sh samples sh samples/upx.sh. Each file goes to the release that
#          packed it. samples/out/upx-d/RESULTS has a line for each one, with the
#          name, the result and what UPX said. The results are:
#          identical  the file is the original one, byte by byte;
#          different  there is a file, and it is not the original one;
#          unpacked   there is a file, and no original to compare it with;
#          refused    UPX did not unpack it.
#          The programs of UPX have no original, so what comes out of them is
#          kept, and cargo xtask matrix uses it as the original.
# @author Santiago Caicedo
# @date 2026-12-27
# @since 0.4.0
# @copyright Apache-2.0
set -eu

cd "$(dirname -- "$0")/out"
results=upx-d/RESULTS

# Prints an error and stops.
die() {
    echo "upx.sh: $*" >&2
    exit 1
}

[ -d /opt/upx ] || die 'run it with ./dev.sh samples sh samples/upx.sh'
[ -f MANIFEST ] || die 'there are no samples: run samples/build.sh before'
rm -rf upx-d
mkdir upx-d

while read -r name state _; do
    case $state in
        packed | restubbed | tampered | evasive) ;;
        *) continue ;;
    esac
    # The version is what follows "upx-", up to a letter or a dash. What another
    # stub packed is given to the release that it comes from.
    version=$(printf '%s\n' "$name" | sed 's/^\(.*\.\)\{0,1\}upx-\([0-9.]*[0-9]\).*/\2/')
    [ -x "/opt/upx/$version/upx" ] || die "$name: there is no release $version"
    result=refused
    if log=$("/opt/upx/$version/upx" -q -d -o upx-d/file "$name" 2>&1); then
        original=${name%%.upx-*}
        if [ "$original" = "$name" ]; then
            result=unpacked
            mv upx-d/file "upx-d/$name"
        elif cmp -s upx-d/file "$original"; then
            result=identical
        else
            result=different
        fi
    fi
    rm -f upx-d/file
    reason=$(printf '%s\n' "$log" | sed -n 's/^upx: [^:]*: //p' | head -n 1)
    printf '%-44s %-9s %s\n' "$name" "$result" "$reason" >>"$results"
done <MANIFEST

awk '{ count[$2]++ } END { for (result in count) print count[result], result }' "$results" | sort -rn
