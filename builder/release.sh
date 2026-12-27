#!/bin/sh
# @file release.sh
# @brief Builds what a release publishes: a static binary compiled twice and
#        compared, its archive, its bill of materials and the text of its
#        notes. The release workflow runs it, and so can anybody who wants to
#        reproduce an archive.
# @author Santiago Caicedo
# @date 2026-12-24
# @since 0.1.0
# @copyright Apache-2.0
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
cd -- "$root"

# Sorting and the messages of the tools do not depend on the machine, and
# neither do the permissions of the files created here.
export LC_ALL=C
umask 022

# Crates that are published without a license file, one per line: the name and
# the version as in `itoa-1.0.19`, a space, and the reason to accept it. It is
# for a license that does not ask for its text to go with the program. For one
# that does, the text is kept in builder/licenses, see its README.md.
without_license=''

# License texts of the crates whose package has none, in directories named as
# above. The version is part of the name, so that a new version needs a new look.
supplied_licenses=builder/licenses

# Prints the usage text.
usage() {
    cat <<'USAGE'
usage: builder/release.sh <command> [arguments]

  version            print the version of the workspace
  notes VERSION      print the section of VERSION in CHANGELOG.md, and fail if
                     it is missing or empty
  check-tag TAG      fail unless TAG is the version of the workspace and its
                     commit is in origin/main
  build TARGET DIR   build and package TARGET twice, compare, check the
                     binary, and write it and its archive to DIR
  sbom TARGET DIR    write to DIR the bill of materials of the binary that
                     build left there

SOURCE_DATE_EPOCH is the time of the last commit unless it is set.
USAGE
}

# Prints an error and stops.
die() {
    echo "release: $*" >&2
    exit 1
}

# Prints the version in [workspace.package] of Cargo.toml.
read_version() {
    awk -F'"' '
        /^\[/ { section = $0 }
        section == "[workspace.package]" && /^version = "/ { print $2; found = 1 }
        END { exit !found }
    ' Cargo.toml || die "no version in Cargo.toml"
}

# Prints what CHANGELOG.md says about one version: the lines below its heading,
# up to the next version or the links at the end, without the blank lines
# around them. Subheadings alone do not count as a description.
notes() {
    [ -f CHANGELOG.md ] || die "CHANGELOG.md does not exist"
    # The version is compared as text and never as a pattern.
    WANTED="## [$1]" awk '
        /^## / || /^\[(Unreleased|[0-9]+\.[0-9]+\.[0-9]+)\]: / {
            inside = index($0 " ", ENVIRON["WANTED"] " ") == 1
            next
        }
        !inside { next }
        /^[[:space:]]*$/ {
            if (body != "") blank = blank "\n"
            next
        }
        {
            body = body blank $0 "\n"
            blank = ""
            if ($0 !~ /^### /) found = 1
        }
        END {
            if (!found) exit 1
            printf "%s", body
        }
    ' CHANGELOG.md || die "CHANGELOG.md has no section for $1, or the section is empty"
}

# Checks that a tag names the version of the sources and a commit of main.
check_tag() {
    expected=v$version
    [ "$1" = "$expected" ] || die "the tag is $1 and Cargo.toml says $expected"
    git merge-base --is-ancestor "refs/tags/$1^{commit}" refs/remotes/origin/main ||
        die "the commit of $1 is not in origin/main"
    echo "release: $1 matches Cargo.toml and is in origin/main"
}

# Compiles the command. The arguments are the target, the directory of the
# sources, an empty directory for the output of cargo, and the home of cargo.
compile() {
    # The last rule that matches wins, so the more specific paths go last. The
    # compiler writes these paths into panic messages.
    sysroot=$(rustc --print sysroot)
    commit=$(rustc -vV | sed -n 's/^commit-hash: //p')
    separator=$(printf '\037')
    flags=--remap-path-prefix=$2=/tailjump
    flags=$flags$separator--remap-path-prefix=$4=/cargo
    flags=$flags$separator--remap-path-prefix=$3=/target
    flags=$flags$separator--remap-path-prefix=$sysroot/lib/rustlib/src/rust=/rustc/$commit
    # The linker of the toolchain instead of the one of the machine: with it,
    # the pinned toolchain is all that decides the bytes of the binary.
    flags=$flags${separator}-Clinker=rust-lld
    (
        cd -- "$2"
        CARGO_ENCODED_RUSTFLAGS=$flags CARGO_INCREMENTAL=0 CARGO_TARGET_DIR=$3 \
            CARGO_HOME=$4 cargo auditable build --release --locked --package tailjump-cli --target "$1"
    )
}

# Checks that a binary is static, starts, and can describe itself.
check_binary() {
    file=$1
    target=$2
    # The binary is a static position-independent executable: it has a dynamic
    # section, with the relocations it applies to itself, and no NEEDED entry.
    segments=$(readelf --program-headers --wide "$file")
    dynamic=$(readelf --dynamic --wide "$file")
    case $segments in
        *INTERP*) die "$file asks for a dynamic linker" ;;
    esac
    case $dynamic in
        *NEEDED*) die "$file needs shared libraries" ;;
    esac
    sections=$(readelf --sections --wide "$file")
    case $sections in
        *.dep-v0*) ;;
        *) die "$file does not carry the list of its dependencies" ;;
    esac
    echo "release: static, no interpreter and no shared libraries"

    case $target in
        "$(uname -m)"-*) ;;
        *)
            echo "release: not executed, this machine is $(uname -m)"
            return 0
            ;;
    esac
    [ "$("$file" --version)" = "tailjump $version" ] || die "wrong output of --version"
    # Only x86-64 programs are described; any other one is refused with code 3.
    case $target in
        x86_64-*) expected=0 ;;
        *) expected=3 ;;
    esac
    code=0
    "$file" info "$file" || code=$?
    [ "$code" -eq "$expected" ] || die "info on itself gave exit code $code, expected $expected"
    echo "release: runs, and info on itself gives exit code $code"
}

# Copies the license files of every third-party crate in the dependency tree of
# the command, from the sources that cargo downloaded. Crates that only run
# during the build are included. The arguments are the target, the home of cargo
# and the directory to fill.
collect_licenses() {
    tree=$(CARGO_HOME=$2 cargo tree --locked --package tailjump-cli --target "$1" \
        --edges normal,build --no-dedupe --prefix none --format '{p}')
    # A line is `name vVERSION`, with a path after it for the crates of this
    # repository, which are under the LICENSE at the top of the archive.
    crates=$(printf '%s\n' "$tree" | awk '$3 !~ /^\(\// { print $1 "-" substr($2, 2) }' | sort -u)
    [ -n "$crates" ] || die "found no third-party crates"
    for crate in $crates; do
        source=
        for candidate in "$2"/registry/src/*/"$crate"; do
            [ -d "$candidate" ] || continue
            [ -z "$source" ] || die "more than one source of $crate"
            source=$candidate
        done
        [ -n "$source" ] || die "the source of $crate is not in the registry"
        mkdir -p "$3/$crate"
        find "$source" -maxdepth 1 -type f \( -iname 'licen[sc]e*' -o -iname 'unlicense*' \
            -o -iname 'copying*' -o -iname 'copyright*' -o -iname 'notice*' \) \
            -exec cp {} "$3/$crate/" \;
        if ! rmdir "$3/$crate" 2>/dev/null; then
            [ ! -d "$supplied_licenses/$crate" ] ||
                die "$crate has a license file now, remove $supplied_licenses/$crate"
            continue
        fi
        # The directory was empty.
        if [ -d "$supplied_licenses/$crate" ]; then
            mkdir "$3/$crate"
            cp "$supplied_licenses/$crate"/* "$3/$crate/"
            echo "release: $crate has no license file, took the one in $supplied_licenses"
            continue
        fi
        reason=$(printf '%s\n' "$without_license" | sed -n "s/^$crate //p")
        [ -n "$reason" ] || die "$crate has no license file, see without_license"
        echo "release: $crate has no license file: $reason"
    done
    # A text that no crate of the tree uses belongs to a version that is gone.
    for kept in "$supplied_licenses"/*/; do
        [ -d "$kept" ] || continue
        # Not `name`: the functions of a shell script share their variables.
        kept=$(basename "$kept")
        printf '%s\n' "$crates" | grep -qxF -- "$kept" ||
            die "$supplied_licenses/$kept is for a crate that is not a dependency"
    done
}

# Writes the archive of one build. Names are sorted, and times, owners and
# permissions are fixed, so the same content always gives the same archive. The
# arguments are the target, the binary, the home of cargo and an empty directory.
package() {
    name=tailjump-$version-$1
    mkdir -p "$4/$name/licenses"
    cp "$2" "$4/$name/tailjump"
    cp LICENSE README.md "$4/$name/"
    collect_licenses "$1" "$3" "$4/$name/licenses"
    tar --create --format=ustar --sort=name --mtime="@$SOURCE_DATE_EPOCH" \
        --owner=0 --group=0 --numeric-owner --mode=u=rwX,go=rX \
        --directory="$4" --file="$4/$name.tar" "$name"
    gzip -n -9 <"$4/$name.tar" >"$4/$name.tar.gz"
}

# Builds one target twice, from different directories, and packages it.
# Where cargo-auditable has to be. Cargo mixes the path of the program that
# wraps the compiler into the names of the symbols of the workspace crates, so
# the same sources give another binary when the tool is somewhere else.
auditable=/usr/local/bin/cargo-auditable

build() {
    target=$1
    found=$(command -v cargo-auditable) || die "cargo-auditable is not installed"
    [ "$found" = "$auditable" ] ||
        die "cargo-auditable is at $found; it must be at $auditable, because its path changes the binary"
    mkdir -p -- "$2"
    out=$(CDPATH='' cd -- "$2" && pwd)
    if [ -z "${SOURCE_DATE_EPOCH:-}" ]; then
        SOURCE_DATE_EPOCH=$(git log -1 --pretty=%ct) ||
            die "cannot read the time of the commit, set SOURCE_DATE_EPOCH"
    fi
    export SOURCE_DATE_EPOCH

    work=$(mktemp -d)
    trap 'rm -rf "$work"' EXIT
    trap 'exit 1' HUP INT TERM
    copy=$work/a-copy-in-another-directory
    mkdir "$copy" "$work/first" "$work/second" "$work/cargo"
    # LICENSE is what the links named LICENSE in the crates point to.
    cp -R .cargo Cargo.toml Cargo.lock LICENSE rust-toolchain.toml crates testing xtask "$copy/"

    echo "release: building $target, SOURCE_DATE_EPOCH=$SOURCE_DATE_EPOCH"
    cargo_home=${CARGO_HOME:-$HOME/.cargo}
    compile "$target" "$root" "$work/first" "$cargo_home"
    # The second build changes every path the first one saw: the sources, the
    # output, and the registry, which is where the dependencies are compiled from.
    cp -R "$cargo_home/registry" "$work/cargo/registry"
    compile "$target" "$copy" "$work/second" "$work/cargo"
    first=$work/first/$target/release/tailjump
    second=$work/second/$target/release/tailjump
    (cd -- "$work" && sha256sum "${first#"$work"/}" "${second#"$work"/}")
    cmp "$first" "$second" || die "the two builds differ"
    echo "release: the two builds are identical"

    check_binary "$first" "$target"
    archive=tailjump-$version-$target.tar.gz
    package "$target" "$first" "$cargo_home" "$work/package-first"
    package "$target" "$second" "$work/cargo" "$work/package-second"
    (cd -- "$work" && sha256sum "package-first/$archive" "package-second/$archive")
    cmp "$work/package-first/$archive" "$work/package-second/$archive" ||
        die "the two archives differ"
    echo "release: the two archives are identical"
    cp "$first" "$out/tailjump-$target"
    cp "$work/package-first/$archive" "$out/"
}

# Writes the bill of materials from the list of crates that the binary
# carries, which is what was compiled and not what the manifests allow.
sbom() {
    binary=$2/tailjump-$1
    bom=$2/tailjump-$version-$1.cdx.json
    [ -f "$binary" ] || die "$binary does not exist, run build first"
    SYFT_CHECK_FOR_APP_UPDATE=false syft scan "file:$binary" \
        --source-name tailjump --source-version "$version" \
        --output "cyclonedx-json=$bom"
    # The attestation is refused without a serial number, and a binary whose
    # list was lost would give a valid document with no crates in it.
    grep -Eq '"serialNumber": *"urn:uuid:' "$bom" || die "$bom has no serialNumber"
    grep -q '"pkg:cargo/tailjump-elf@' "$bom" || die "$bom does not list the crates"
    echo "release: wrote $bom"
}

command=${1:-help}
[ $# -eq 0 ] || shift
version=$(read_version)
case $command:$# in
    version:0) echo "$version" ;;
    notes:1) notes "$@" ;;
    check-tag:1) check_tag "$@" ;;
    build:2) build "$@" ;;
    sbom:2) sbom "$@" ;;
    help:0 | -h:0 | --help:0) usage ;;
    *)
        usage >&2
        exit 2
        ;;
esac
