#!/bin/sh
# @file install-tool.sh
# @brief Downloads the tools pinned in tools.lock, checks each sha256 and
#        installs the binary, or all of the archive if it is not one program.
#        Used by the builder images and by CI.
# @author Santiago Caicedo
# @date 2026-12-24
# @since 0.1.0
# @copyright Apache-2.0
set -eu

lock="$(dirname -- "$0")/tools.lock"
dest=/usr/local/bin
machine=$(uname -m)

# Prints an error and stops.
die() {
    echo "install-tool: $*" >&2
    exit 1
}

# Prints the lock line of one tool for this architecture; fails unless there is
# exactly one, with four fields or five.
entry() {
    awk -v name="$1" -v machine="$machine" '
        $1 != name { next }
        NF != 4 && NF != 5 { malformed = 1 }
        (NF == 5 ? $5 : "x86_64") == machine { found++; line = $0 }
        END { if (malformed || found != 1) exit 1; print line }
    ' "$lock"
}

# Downloads, verifies and installs one tool.
install_one() {
    line=$(entry "$1")
    read -r name version sha256 url _ <<LINE
$line
LINE
    case $name in
        # These are not one program, and all of the archive is kept.
        upx-source | upx-stubtools | upx-recovery-tool | upx-unpacker | qiling | blink) binary= ;;
        nasm-source | fortify-headers) binary= ;;
        upx-*) binary=upx ;;
        yara-x) binary=yr ;;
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

    # The package has every processor, and only one program is used.
    if [ "$name" = qemu-x86_64 ]; then
        dpkg-deb --fsys-tarfile "$file" | tar -x -C "$dir/unpacked" ./usr/bin/qemu-x86_64
        mv "$dir/unpacked/usr/bin/qemu-x86_64" "$dest/qemu-x86_64"
        rm -rf "$dir"
        return
    fi

    # Its own installer wants the archive.
    if [ "$name" = kani-bundle ]; then
        mv "$file" "$dest/kani-bundle.tar.gz"
        rm -rf "$dir"
        return
    fi

    case $url in
        # What GitHub makes from a commit has no extension in its address.
        *.tar.gz | *.tar.xz | https://codeload.github.com/*)
            tar -xf "$file" -C "$dir/unpacked"
            if [ -z "$binary" ]; then
                mv "$dir/unpacked"/* "$dest/$name"
                rm -rf "$dir"
                return
            fi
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
    entry "$tool" >/dev/null || die "unknown or malformed entry in tools.lock for $machine: $tool"
done

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
trap 'exit 1' HUP INT TERM
mkdir -p "$dest"

for tool in "$@"; do
    install_one "$tool"
done
