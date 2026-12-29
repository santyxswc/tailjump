#!/bin/sh
# @file debian-snapshot.sh
# @brief Makes apt install the packages of the day that the base image was made.
# @details Runs in the images that are based on Debian, before the first
#          `apt-get update`. The live archive of Debian only has the last version
#          of each package, and snapshot.debian.org keeps all of them. The base
#          images have the address of their own snapshot in a comment of
#          debian.sources, and this puts it in the place of the live one. So the
#          digest of the base image is the only pin, and the packages that are
#          added fit those that it has.
# @author Santiago Caicedo
# @date 2026-12-29
# @since 1.1.0
# @copyright Apache-2.0
set -eu

sources=/etc/apt/sources.list.d/debian.sources
work=$(mktemp)

# Every group of the file has to have its snapshot: one that stays in the live
# archive would not be noticed until a package changes.
awk '
    /^# https?:\/\/snapshot\.debian\.org\/archive\/[a-z-]+\/[0-9]+T[0-9]+Z$/ {
        snapshot = $2
        sub(/^http:/, "https:", snapshot)
        next
    }
    /^URIs:/ {
        if (snapshot == "") exit 1
        print "URIs: " snapshot
        snapshot = ""
        found++
        next
    }
    { print }
    END { if (!found) exit 1 }
' "$sources" >"$work" || {
    echo "debian-snapshot: $sources does not say which snapshot the base image is from" >&2
    exit 1
}
cat "$work" >"$sources"
rm "$work"

# The lists of a snapshot expire and are still the right ones. Their signature is
# checked as always.
cat >/etc/apt/apt.conf.d/99snapshot <<'CONF'
Acquire::Check-Valid-Until "false";
Acquire::Retries "5";
CONF
grep '^URIs:' "$sources"
