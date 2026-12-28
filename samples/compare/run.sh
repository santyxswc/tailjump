#!/bin/sh
# @file run.sh
# @brief Compares tailjump with other tools over the samples, from nothing.
# @details Runs outside the containers and only calls ./dev.sh, because the
#          steps are in different images: the samples, the tools and the judge.
#          The images have to exist: ./dev.sh images stable samples compare.
#          usage: sh samples/compare/run.sh [--write-doc]
#          JOBS (default 2) is how many samples there are at the same time.
# @author Santiago Caicedo
# @date 2026-12-28
# @since 1.0.0
# @copyright Apache-2.0
set -eu

cd "$(dirname -- "$0")/../.."
[ -f samples/out/MANIFEST ] || ./dev.sh samples sh samples/build.sh
[ -f samples/out/upx-d/RESULTS ] || ./dev.sh samples sh samples/upx.sh
./dev.sh cargo xtask compare --prepare
./dev.sh compare env JOBS="${JOBS:-2}" python samples/compare/tools.py
./dev.sh env TAILJUMP_KERNEL_DIFF=1 cargo xtask compare "$@"
