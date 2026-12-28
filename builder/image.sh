#!/bin/sh
# @file image.sh
# @brief Makes the container image of a release from its two archives, and
#        tries it. Nothing is compiled or downloaded: the same archives always
#        give the same image, byte by byte. The release workflow runs it, and so
#        can anybody who wants to check the digest.
# @author Santiago Caicedo
# @date 2026-12-28
# @since 0.7.0
# @copyright Apache-2.0
set -eu

# Sorting and the messages of the tools do not depend on the machine, and
# neither do the permissions of the files created here.
export LC_ALL=C
umask 022

source_url=https://github.com/santyxswc/tailjump
description='Emulates and unpacks x86-64 ELF files without running them on the host'
# Nobody in particular: the number that images without users have by habit.
user=65532:65532

# Prints the usage text.
usage() {
    cat <<'USAGE'
usage: builder/image.sh <command> [arguments]

  build VERSION IN OUT   make the image from the archives of VERSION that are
                         in IN, twice, compare, and write to OUT:
                           tailjump-VERSION-image.tar      the image, for both
                                                           platforms (OCI)
                           tailjump-VERSION-image.digest   its digest
                           tailjump-VERSION-image-ARCH.tar one platform, for
                                                           docker load
  try VERSION FILE       load one of the last ones into Docker, run it as the
                         documentation says, and remove it
USAGE
}

# Prints an error and stops.
die() {
    echo "image: $*" >&2
    exit 1
}

# Prints the SHA-256 of a file.
sum() {
    sha256sum <"$1" | cut -d' ' -f1
}

# Prints the size of a file.
size() {
    stat -c %s "$1"
}

# Moves a file to the blobs of the image, under its own digest. The digest
# stays in $blob and the size in $bytes.
add_blob() {
    blob=$(sum "$1")
    bytes=$(size "$1")
    mv "$1" "$layout/blobs/sha256/$blob"
}

# Writes a tar whose bytes depend only on the files. The arguments are the
# directory, the result and the names.
archive() {
    from=$1
    to=$2
    shift 2
    tar --create --format=ustar --sort=name --mtime="@$epoch" \
        --owner=0 --group=0 --numeric-owner --mode=u=rwX,go=rX \
        --directory="$from" --file="$to" "$@"
}

# Adds the image of one platform. The arguments are the name of the platform in
# an image, that of the processor in the archives, the number that an ELF file
# has for it, and an empty directory. The descriptor is added to $manifests.
add_platform() {
    name=tailjump-$version-$2-unknown-linux-musl
    mkdir -p "$4/unpacked" "$4/root" "$4/docker"
    tar --extract --file="$in/$name.tar.gz" --directory="$4/unpacked"
    program=$4/unpacked/$name/tailjump
    [ -f "$program" ] || die "$name.tar.gz has no program"
    machine=$(od -An -j18 -N2 -tx1 "$program" | tr -d ' \n')
    [ "$machine" = "$3" ] || die "$name.tar.gz has a program for another processor, $machine"
    # The time of the archive, which is that of the commit.
    time=$(stat -c %Y "$program")
    [ "${epoch:=$time}" = "$time" ] || die "the two archives have different times"
    created=$(date -u -d "@$epoch" +%Y-%m-%dT%H:%M:%SZ)

    # The licenses ask to go with the program. There is nothing else.
    mv "$program" "$4/unpacked/$name/LICENSE" "$4/unpacked/$name/licenses" "$4/root/"
    archive "$4/root" "$4/layer.tar" LICENSE licenses tailjump
    layer_content=$(sum "$4/layer.tar")
    gzip -n -9 "$4/layer.tar"
    cp "$4/layer.tar.gz" "$4/docker/layer.tar.gz"
    add_blob "$4/layer.tar.gz"
    layer=$blob
    layer_bytes=$bytes

    cat >"$4/config.json" <<JSON
{"architecture":"$1","config":{"Entrypoint":["/tailjump"],"Labels":{$notes},"User":"$user","WorkingDir":"/"},"created":"$created","history":[{"created":"$created","created_by":"builder/image.sh"}],"os":"linux","rootfs":{"diff_ids":["sha256:$layer_content"],"type":"layers"}}
JSON
    cp "$4/config.json" "$4/docker/config.json"
    add_blob "$4/config.json"
    cat >"$4/manifest.json" <<JSON
{"annotations":{$notes},"config":{"digest":"sha256:$blob","mediaType":"application/vnd.oci.image.config.v1+json","size":$bytes},"layers":[{"digest":"sha256:$layer","mediaType":"application/vnd.oci.image.layer.v1.tar+gzip","size":$layer_bytes}],"mediaType":"application/vnd.oci.image.manifest.v1+json","schemaVersion":2}
JSON
    add_blob "$4/manifest.json"
    manifests=${manifests:+$manifests,}'{"digest":"sha256:'$blob'","mediaType":"application/vnd.oci.image.manifest.v1+json","platform":{"architecture":"'$1'","os":"linux"},"size":'$bytes'}'

    # The same configuration and layer in the format of docker save, which every
    # version of Docker can load.
    cat >"$4/docker/manifest.json" <<JSON
[{"Config":"config.json","RepoTags":["tailjump:$version-$1"],"Layers":["layer.tar.gz"]}]
JSON
    archive "$4/docker" "$result/tailjump-$version-image-$1.tar" config.json layer.tar.gz manifest.json
}

# Makes the image once. The arguments are an empty directory to work in and
# another one for the results.
make_image() {
    layout=$1/layout
    result=$2
    epoch=
    manifests=
    notes='"org.opencontainers.image.description":"'$description'","org.opencontainers.image.licenses":"Apache-2.0","org.opencontainers.image.source":"'$source_url'","org.opencontainers.image.title":"tailjump","org.opencontainers.image.version":"'$version'"'
    mkdir -p "$layout/blobs/sha256" "$result"
    add_platform amd64 x86_64 3e00 "$1/amd64"
    add_platform arm64 aarch64 b700 "$1/arm64"

    cat >"$1/index.json" <<JSON
{"annotations":{$notes},"manifests":[$manifests],"mediaType":"application/vnd.oci.image.index.v1+json","schemaVersion":2}
JSON
    add_blob "$1/index.json"
    printf '{"imageLayoutVersion":"1.0.0"}\n' >"$layout/oci-layout"
    cat >"$layout/index.json" <<JSON
{"manifests":[{"annotations":{"org.opencontainers.image.ref.name":"$version"},"digest":"sha256:$blob","mediaType":"application/vnd.oci.image.index.v1+json","size":$bytes}],"mediaType":"application/vnd.oci.image.index.v1+json","schemaVersion":2}
JSON
    archive "$layout" "$result/tailjump-$version-image.tar" blobs index.json oci-layout
    echo "sha256:$blob" >"$result/tailjump-$version-image.digest"
}

# Makes the image twice, in different directories, and writes it.
build() {
    version=$1
    case $version in
        *[!0-9.]* | '') die "$version is not a version" ;;
    esac
    in=$(CDPATH='' cd -- "$2" && pwd)
    mkdir -p -- "$3"
    out=$(CDPATH='' cd -- "$3" && pwd)
    make_image "$work/once" "$work/first"
    make_image "$work/again-in-another-directory" "$work/second"
    (cd -- "$work" && sha256sum first/* second/*)
    for file in "$work/first"/*; do
        cmp "$file" "$work/second/${file##*/}" || die "the two images differ"
    done
    echo "image: the two images are identical"
    cp "$work/first"/* "$out/"
    echo "image: $(cat "$out/tailjump-$version-image.digest")"
}

# Runs the image with the options that the documentation recommends. The
# arguments are more options, the image and those of tailjump.
contained() {
    docker run --rm --pull=never --network none --read-only --cap-drop ALL \
        --security-opt no-new-privileges "$@"
}

# Checks what doctor says in a container. The arguments are more options and the
# image.
check_confined() {
    contained "$@" doctor
    # Landlock, seccomp and no_new_privs.
    active=$(contained "$@" doctor --json | grep -c '"active": true') || true
    [ "$active" -eq 3 ] || die "tailjump is not confined with: $*"
}

# Runs the image of one platform.
try() {
    version=$1
    file=$2
    arch=${file##*-image-}
    image=tailjump:$version-${arch%.tar}
    docker load --input "$file"
    trap 'rm -rf "$work"; docker image rm "$image" >/dev/null' EXIT

    [ "$(contained "$image" --version)" = "tailjump $version" ] || die "wrong output of --version"
    [ "$(docker image inspect --format '{{.Config.User}}' "$image")" = "$user" ] ||
        die "the image does not have its user"
    if docker run --rm --pull=never --entrypoint /bin/sh "$image" -c true 2>"$work/shell"; then
        die "there is a shell in the image"
    fi
    grep -q 'no such file' "$work/shell" || die "another error: $(cat "$work/shell")"

    echo "image: with the filter of Docker"
    check_confined "$image"
    echo "image: without it"
    check_confined --security-opt seccomp=unconfined "$image"

    # Code that ends with exit(0): xor edi, edi; mov eax, 60; syscall.
    mkdir "$work/sample" "$work/out"
    printf '\061\377\270\074\0\0\0\017\005' >"$work/sample/exit.bin"
    contained --user "$(id -u):$(id -g)" \
        --volume "$work/sample:/sample:ro" --volume "$work/out:/out" "$image" \
        run --raw /sample/exit.bin --trace /out/exit.jsonl | tee "$work/report"
    grep -qx 'confinement  Landlock and seccomp' "$work/report" || die "it was not confined"
    grep -qx 'outcome      exited with code 0' "$work/report" || die "the sample ended otherwise"
    [ "$(stat -c %a "$work/out/exit.jsonl")" = 600 ] || die "the trace is not private"
    echo "image: $image works"
}

command=${1:-help}
[ $# -eq 0 ] || shift
case $command:$# in
    build:3 | try:2) ;;
    help:0 | -h:0 | --help:0)
        usage
        exit 0
        ;;
    *)
        usage >&2
        exit 2
        ;;
esac

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
trap 'exit 1' HUP INT TERM
"$command" "$@"
