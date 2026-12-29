#!/bin/sh
# @file dev.sh
# @brief Single entry point of the containerized development environment:
#        builds the images and runs commands inside them.
# @author Santiago Caicedo
# @date 2026-12-24
# @since 0.1.0
# @copyright Apache-2.0
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)

label=project=tailjump
stable_image=tailjump-dev:stable
nightly_image=tailjump-dev:nightly
samples_image=tailjump-samples:latest
compare_image=tailjump-compare:latest
# Each checkout builds into its own volume. Every checkout is mounted at the
# same path inside the container, and cargo decides what is up to date by path
# and time: two checkouts sharing one build directory could each run what the
# other compiled.
target_prefix=tailjump-target-
target_volume=$target_prefix$(printf '%s' "$root" | sha256sum | cut -c1-12)
cargo_volume=tailjump-cargo
budget_gb=14

# Prints the usage text.
usage() {
    cat <<'USAGE'
usage: ./dev.sh <command> [arguments]

  images [NAME...]       build the images named: stable, nightly, samples and
                         compare; without names, all but compare
  fetch [--unlocked] [DIR | --manifest-path FILE]
                         download dependencies and, for the workspace itself,
                         the advisory database (the only command with network);
                         --unlocked allows Cargo.lock to be created or updated
  fetch --audits         download the audit sets that cargo-vet imports and
                         rewrite supply-chain/imports.lock
  fetch --suggest        print what is left to audit: for each exempted crate, the
                         closest version that an imported set covers and the
                         size of the difference; it changes no file
  fetch --exempt         record as exemptions, in supply-chain/config.toml,
                         the dependencies that no audit covers, and drop the
                         exemptions that are no longer needed
  run CMD...             run a command in the stable image, without network
  CMD...                 same as run
  nightly CMD...         run a command in the nightly image, without network
  samples CMD...         run a command in the samples image, without network
  compare CMD...         run a command in the image with the tools that tailjump
                         is compared with, without network
  disk                   show the disk used by images and volumes
  clean [--all]          remove the build volume of this checkout; with --all
                         the build volumes of every checkout, the registry
                         volume and the images
  help                   show this text

TAILJUMP_CPUS (default 4) and TAILJUMP_MEMORY (default 6g) limit each container.
TAILJUMP_SECCOMP=unconfined removes the system call filter of the container,
which only load-diff --exact needs.
USAGE
}

# Prints an error and stops.
die() {
    echo "dev.sh: $*" >&2
    exit 1
}

# Stops with a hint when an image has not been built yet.
require_image() {
    docker image inspect "$1" >/dev/null 2>&1 && return 0
    name=${1#tailjump-}
    name=${name#dev:}
    die "$1 is missing, run ./dev.sh images ${name%:latest}"
}

# Creates a labelled volume on first use and hands it to the calling user.
ensure_volume() {
    docker volume inspect "$1" >/dev/null 2>&1 && return 0
    docker volume create --label "$label" "$1" >/dev/null
    # A new volume belongs to root. This one-off root container only runs chown,
    # with no network and no other capability.
    if ! docker run --rm --pull=never --network=none --read-only --user 0:0 \
        --cap-drop=ALL --cap-add=CHOWN --security-opt=no-new-privileges \
        -v "$1:/volume" "$stable_image" chown "$(id -u):$(id -g)" /volume; then
        docker volume rm "$1" >/dev/null
        die "could not prepare volume $1"
    fi
}

# Runs docker run with the hardening shared by every container; the arguments
# are further options, the image and the command.
sandbox() {
    tty=
    if [ -t 0 ] && [ -t 1 ]; then
        tty=--tty
    fi
    # The repository is writable, because formatters and lock files need it, and
    # what a build writes there shows up in git status. The git metadata does
    # not: a build script that could write a hook or change the configuration
    # would run code on the host at the next commit. It is mounted read-only.
    git_dir=
    if [ -e "$root/.git" ]; then
        git_dir="$root/.git:/work/.git:ro"
    fi
    # Docker's system call filter refuses personality(2) with the flag that
    # switches address randomization off, which the comparison of the loader
    # with the kernel needs to compare addresses exactly. CI removes the filter
    # for that step, on a machine that is thrown away. It stays on otherwise.
    seccomp=
    case ${TAILJUMP_SECCOMP:-} in
        '') ;;
        unconfined) seccomp=--security-opt=seccomp=unconfined ;;
        *) die "TAILJUMP_SECCOMP can only be unconfined" ;;
    esac
    docker run --rm --init --interactive ${tty:+"$tty"} --pull=never \
        --user "$(id -u):$(id -g)" --read-only --cap-drop=ALL \
        --security-opt=no-new-privileges ${seccomp:+"$seccomp"} --pids-limit 4096 \
        --tmpfs /tmp:rw,exec,nosuid,nodev,size=1g,mode=1777 \
        --cpus "${TAILJUMP_CPUS:-4}" --memory "${TAILJUMP_MEMORY:-6g}" \
        --volume "$root:/work" ${git_dir:+--volume "$git_dir"} --workdir /work \
        "$@"
}

# Runs sandbox with the build and registry volumes; the first argument is the image.
cargo_sandbox() {
    image=$1
    shift
    require_image "$image"
    ensure_volume "$target_volume"
    ensure_volume "$cargo_volume"
    # Created here so that Docker does not create the mount point as root.
    mkdir -p "$root/target"
    sandbox --volume "$target_volume:/work/target" --volume "$cargo_volume:/cargo" \
        --env CARGO_TARGET_DIR=/work/target "$@"
}

# Runs a command in a development image without network; first argument is the image.
offline() {
    image=$1
    shift
    [ $# -gt 0 ] || die "no command given"
    cargo_sandbox "$image" --network=none --env CARGO_NET_OFFLINE=true "$image" "$@"
}

# Builds one image; the argument is stable, nightly, samples or compare.
build_image() {
    case $1 in
        stable)
            docker build --label "$label" --target stable --tag "$stable_image" \
                --file "$root/builder/dev.Dockerfile" "$root/builder"
            ;;
        nightly)
            docker build --label "$label" --target nightly --tag "$nightly_image" \
                --file "$root/builder/dev.Dockerfile" "$root/builder"
            ;;
        samples)
            docker build --label "$label" --tag "$samples_image" \
                --file "$root/builder/samples.Dockerfile" "$root"
            ;;
        compare)
            docker build --label "$label" --tag "$compare_image" \
                --file "$root/builder/compare.Dockerfile" "$root/builder"
            ;;
        *) die "unknown image $1 (stable, nightly, samples or compare)" ;;
    esac
}

# Builds the images named, or the three that the development needs.
build_images() {
    [ $# -gt 0 ] || set -- stable nightly samples
    for name in "$@"; do
        build_image "$name"
    done
}

# Downloads the dependencies of one manifest, with network.
fetch() {
    if [ "${1:-}" = --audits ]; then
        [ $# -eq 1 ] || die "usage: fetch --audits"
        cargo_sandbox "$stable_image" "$stable_image" cargo vet regenerate imports
        return
    fi
    # It compares with the whole sets, and imports.lock keeps only what is used.
    if [ "${1:-}" = --suggest ]; then
        [ $# -eq 1 ] || die "usage: fetch --suggest"
        # Away from /work, because it calls git, and the metadata of a worktree
        # is not in the container.
        cargo_sandbox "$stable_image" --workdir /tmp "$stable_image" \
            cargo vet suggest --manifest-path /work/Cargo.toml
        return
    fi
    # An exemption admits a crate that nobody trusted has audited. It is
    # written to a reviewed file, so the pull request shows each one.
    if [ "${1:-}" = --exempt ]; then
        [ $# -eq 1 ] || die "usage: fetch --exempt"
        cargo_sandbox "$stable_image" "$stable_image" cargo vet regenerate exemptions
        return
    fi
    locked=--locked
    if [ "${1:-}" = --unlocked ]; then
        locked=
        shift
    fi
    case $# in
        0) manifest=Cargo.toml ;;
        1) manifest=${1%/}/Cargo.toml ;;
        2)
            [ "$1" = --manifest-path ] || die "usage: fetch [--unlocked] [DIR | --manifest-path FILE]"
            manifest=$2
            ;;
        *) die "usage: fetch [--unlocked] [DIR | --manifest-path FILE]" ;;
    esac
    cargo_sandbox "$stable_image" "$stable_image" \
        cargo fetch ${locked:+"$locked"} --manifest-path "$manifest"
    # cargo-deny reads the advisory database from the registry volume, so that
    # the check itself runs without network like everything else.
    if [ "$manifest" = Cargo.toml ] && [ -f "$root/deny.toml" ]; then
        cargo_sandbox "$stable_image" "$stable_image" cargo deny fetch db
    fi
}

# Prints every labelled image and volume with its size, and fails above the budget.
disk() {
    # The nightly image contains all the layers of the stable one, so the stable
    # one is left out of the total when both exist.
    shared=
    if docker image inspect "$nightly_image" >/dev/null 2>&1; then
        shared=$(docker image inspect --format '{{.Id}}' "$stable_image" 2>/dev/null || true)
    fi
    images=$(docker image ls --no-trunc --filter "label=$label" \
        --format 'image {{.Repository}}:{{.Tag}} {{.Size}} {{.ID}}')
    volumes=$(docker system df --verbose \
        --format '{{range .Volumes}}volume {{.Name}} {{.Size}} {{.Labels}}{{println}}{{end}}' |
        awk -v label="$label" 'index("," $4 ",", "," label ",")')
    printf '%s\n%s\n' "$images" "$volumes" |
        awk -v shared="$shared" -v budget="$budget_gb" '
            # Converts a Docker size such as 1.5GB to bytes.
            function bytes(size, unit) {
                unit = size
                sub(/^[0-9.]+/, "", unit)
                if (unit == "kB") return size * 1e3
                if (unit == "MB") return size * 1e6
                if (unit == "GB") return size * 1e9
                if (unit == "TB") return size * 1e12
                return size + 0
            }
            NF == 0 { next }
            {
                note = ""
                if ($1 == "image" && $4 == shared) note = "  (part of nightly)"
                else total += bytes($3)
                printf "%-7s %-28s %10s%s\n", $1, $2, $3, note
            }
            END {
                printf "total %.2f GB, budget %d GB\n", total / 1e9, budget
                if (total > budget * 1e9) {
                    print "dev.sh: over the disk budget, see ./dev.sh clean" > "/dev/stderr"
                    exit 1
                }
            }'
}

# Removes the build volume of this checkout; with --all the build volumes of
# every checkout, the registry volume and the images.
clean() {
    case ${1:-} in
        '' | --all) ;;
        *) die "usage: clean [--all]" ;;
    esac
    remove_volume "$target_volume"
    [ "${1:-}" = --all ] || return 0
    # Only volumes that carry the project label and the project prefix.
    docker volume ls --quiet --filter "label=$label" --filter "name=$target_prefix" |
        while read -r volume; do
            case $volume in
                "$target_prefix"*) remove_volume "$volume" ;;
            esac
        done
    remove_volume "$cargo_volume"
    for image in "$nightly_image" "$stable_image" "$samples_image" "$compare_image"; do
        if docker image inspect "$image" >/dev/null 2>&1; then
            docker image rm "$image"
        fi
    done
}

# Removes one volume if it exists.
remove_volume() {
    if docker volume inspect "$1" >/dev/null 2>&1; then
        docker volume rm "$1"
    fi
}

command=${1:-help}
case $command in
    images | fetch | run | nightly | samples | compare | disk | clean | help) [ $# -eq 0 ] || shift ;;
    -h | --help) command=help ;;
    -*) die "unknown option $command" ;;
    *) command=run ;;
esac

case $command in
    images) build_images "$@" ;;
    fetch) fetch "$@" ;;
    run) offline "$stable_image" "$@" ;;
    nightly) offline "$nightly_image" "$@" ;;
    samples)
        [ $# -gt 0 ] || die "no command given"
        require_image "$samples_image"
        sandbox --network=none "$samples_image" "$@"
        ;;
    compare)
        [ $# -gt 0 ] || die "no command given"
        require_image "$compare_image"
        sandbox --network=none "$compare_image" "$@"
        ;;
    disk) disk ;;
    clean) clean "$@" ;;
    help) usage ;;
esac
