#!/bin/sh
# @file install-tool.sh
# @brief Downloads the tools pinned in tools.lock, checks each sha256 and
#        installs the binary. Used by the builder images and by CI.
# @author Santiago Caicedo
# @date 2026-12-24
# @since 0.1.0
# @copyright Apache-2.0
set -eu

lock="$(dirname -- "$0")/tools.lock"
dest=/usr/local/bin

# Prints an error and stops.
die() {
    echo "install-tool: $*" >&2
    exit 1
}

# Prints the lock line of one tool; fails unless there is exactly one, with four fields.
entry() {
    awk -v name="$1" '
        $1 == name { found++; fields = NF; line = $0 }
        END { if (found != 1 || fields != 4) exit 1; print line }
    ' "$lock"
}

# Downloads, verifies and installs one tool.
install_one() {
    line=$(entry "$1")
    read -r name version sha256 url <<LINE
$line
LINE
    case $name in
        upx-*) binary=upx ;;
        *) binary=$name ;;
    esac

    dir="$work/$name"
    mkdir -p "$dir/unpacked"
    file="$dir/${url##*/}"
    echo "install-tool: $name $version"
    curl --proto '=https' --tlsv1.2 --fail --silent --show-error --location \
        --retry 3 --output "$file" "$url"
    echo "$sha256  $file" | sha256sum -c - >/dev/null ||
        die "sha256 mismatch for $name ($url)"

    case $url in
        *.tar.gz | *.tar.xz)
            tar -xf "$file" -C "$dir/unpacked"
            source=$(find "$dir/unpacked" -type f -name "$binary")
            [ -f "$source" ] || die "expected one file named $binary in the archive of $name"
            ;;
        *) source=$file ;;
    esac

    cp "$source" "$dest/$binary"
    chmod 0755 "$dest/$binary"
    rm -rf "$dir"
}

if [ "${1:-}" = --dest ]; then
    [ $# -ge 2 ] || die "--dest needs a directory"
    dest=$2
    shift 2
fi
[ $# -gt 0 ] || die "usage: install-tool.sh [--dest DIR] NAME..."
[ -r "$lock" ] || die "cannot read $lock"

# Every name is checked before the first download.
for tool in "$@"; do
    entry "$tool" >/dev/null || die "unknown or malformed entry in tools.lock: $tool"
done

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
trap 'exit 1' HUP INT TERM
mkdir -p "$dest"

for tool in "$@"; do
    install_one "$tool"
done
