# @file samples.Dockerfile
# @brief Image that compiles the test samples and packs them with several
#        pinned UPX releases, and with one whose source was changed.
# @details What needs another compiler is made in stages of its own, from the
#          sources in samples/src, and only the programs are in the image. The
#          context is the root of the repository. samples.Dockerfile.dockerignore
#          says what of it is sent.
# @author Santiago Caicedo
# @date 2026-12-24
# @since 0.1.0
# @copyright Apache-2.0

# The same base as the development image, so it is downloaded once.
FROM rust:1.100.1-slim-trixie@sha256:ad7ede69a91f2774ba938f9beeb7971568f056854f269b7be7b27cfb4d72062e AS debian

# Programs with the C library of GNU and with the standard library of Rust. The
# ones of musl are compiled by samples/build.sh.
FROM debian AS native
COPY samples/src/hello.c samples/src/table.c samples/src/hello.rs /src/
WORKDIR /out
RUN cc='gcc -std=c11 -O2 -Wall -Wextra -Werror' \
    && $cc -static -no-pie -o hello-glibc-static /src/hello.c \
    && $cc -static-pie -fPIE -o hello-glibc-static-pie /src/hello.c \
    && $cc -pie -fPIE -o hello-glibc-dynamic /src/hello.c \
    && $cc -static -no-pie -o table-glibc-static /src/table.c \
    && rust='rustc --edition 2024 -C opt-level=2 -C strip=debuginfo' \
    && $rust -C target-feature=+crt-static -C relocation-model=static -o hello-rust-static /src/hello.rs \
    && $rust -C target-feature=+crt-static -o hello-rust-static-pie /src/hello.rs \
    && $rust -o hello-rust-dynamic /src/hello.rs
# What the dynamic ones need, with the paths that they have here.
RUN mkdir -p /libraries/lib64 /libraries/lib/x86_64-linux-gnu \
    && cp -L /lib64/ld-linux-x86-64.so.2 /libraries/lib64/ \
    && cp -L /lib/x86_64-linux-gnu/libc.so.6 /lib/x86_64-linux-gnu/libgcc_s.so.1 \
        /libraries/lib/x86_64-linux-gnu/

FROM golang:1.27.5-alpine3.25@sha256:8a75a689dd0c842764e6df05ff6d8a06fd2c2824f3668352f747bef28e6b39fa AS go
COPY samples/src/hello.go /src/
WORKDIR /out
# Position independent, a program of Go asks for a dynamic linker and for no
# library.
ENV CGO_ENABLED=0 GOTOOLCHAIN=local GOFLAGS=-trimpath
RUN go build -o hello-go-static /src/hello.go \
    && go build -buildmode=pie -o hello-go-dynamic /src/hello.go

# UPX with other stubs. Its tools for stubs are old programs of 32 bits.
FROM debian AS upx
# hadolint ignore=DL3008
RUN dpkg --add-architecture i386 \
    && apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates cmake curl g++ \
        libc6:i386 make patch perl-base python3 xz-utils zlib1g:i386 \
    && rm -rf /var/lib/apt/lists/*
COPY builder/install-tool.sh builder/tools.lock /opt/tailjump/
RUN /opt/tailjump/install-tool.sh --dest /opt upx-source upx-stubtools
COPY samples/src/upx /opt/changes
RUN sh /opt/changes/build.sh /opt/upx-source /opt/upx-stubtools /out

FROM alpine:3.25.1@sha256:deacde40308b959536d03736c06b3d40e090189155a25fe244ec5c606cf9dc2e

COPY builder/install-tool.sh builder/tools.lock /opt/tailjump/

# curl is only needed while downloading. Alpine drops old package versions, so
# they are not pinned.
# hadolint ignore=DL3018
RUN apk add --no-cache build-base nasm \
    && apk add --no-cache --virtual .fetch curl \
    && for version in 3.96 4.2.4 5.0.0 5.3.1; do \
        /opt/tailjump/install-tool.sh --dest "/opt/upx/$version" "upx-$version" || exit 1; \
    done \
    && apk del .fetch

COPY --from=native /libraries/ /
COPY --from=native /out/ /opt/programs/
COPY --from=go /out/ /opt/programs/
COPY --from=upx /out/ /opt/upx/

ENV HOME=/tmp
