#!/bin/sh
# @file build.sh
# @brief Compiles UPX with a stub that nobody else has, once for each change.
# @details Runs while the samples image is built, without network. The arguments
#          are the directory with the source of UPX, the one with its tools for
#          stubs, and where the programs go. Before changing anything it compiles
#          the stubs of the release again and checks that they are the ones that
#          UPX distributes, so a difference in the results comes from the patch.
# @author Santiago Caicedo
# @date 2026-12-27
# @since 0.6.0
# @copyright Apache-2.0
set -eu

patches=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
source=$1
tools=$2
dest=$3
stubs='amd64-linux.elf-entry.h amd64-linux.elf-so_entry.h amd64-linux.elf-fold.h amd64-linux.elf-so_fold.h'
# The packer has the paths of its sources inside, so a name that changes would give
# another program each time.
work=/tmp/tailjump-upx
mkdir "$work"

# Compiles the stubs for x86-64 again. The tools have an old compiler with the
# name of the one of this machine, so nothing else finds them.
make_stubs() {
    # shellcheck disable=SC2086 # the names are separate words
    (cd "$work/upx/src/stub" && rm -rf $stubs tmp .*-stamp && PATH="$tools:$PATH" make STUBS="$stubs" all >"$work/log" 2>&1) || {
        tail -n 40 "$work/log" >&2
        exit 1
    }
}

# Applies some patches to the tree in $work/upx, and compiles its stubs.
change() {
    for name in "$@"; do
        patch -s -d "$work/upx" -p1 <"$patches/$name.patch"
    done
    make_stubs
}

# Compiles the packer of the tree. What did not change since the last time that
# this tree was compiled is not compiled again.
compile() {
    if ! {
        cmake -S "$work/upx" -B "$work/upx/build" -DCMAKE_BUILD_TYPE=Release \
            -DUPX_CONFIG_DISABLE_SELF_PACK_TEST=ON -DCMAKE_EXE_LINKER_FLAGS=-static &&
            cmake --build "$work/upx/build" --target upx --parallel "$(nproc)"
    } >"$work/log" 2>&1; then
        tail -n 40 "$work/log" >&2
        exit 1
    fi
}

# Saves the tree, or puts a saved one in its place, always with the same path and
# the same dates.
save() {
    cp -a "$work/upx" "$work/$1"
}
restore() {
    rm -rf "$work/upx"
    cp -a "$work/$1" "$work/upx"
}

# Keeps the packer of the tree with a name.
keep() {
    mkdir -p "$dest/5.3.1+$1"
    strip -o "$dest/5.3.1+$1/upx" "$work/upx/build/upx"
}

cp -R "$source" "$work/upx"
make_stubs
for stub in $stubs; do
    cmp "$source/src/stub/$stub" "$work/upx/src/stub/$stub"
done
echo 'the stubs of the release are the ones that its source gives'
compile
save release

# This one changes what every file includes.
change marks
compile
keep marks
save marks
for name in constants xor order; do
    restore release
    change "$name"
    compile
    keep "$name"
done
restore marks
change constants xor order
compile
keep all
rm -rf "$work"
