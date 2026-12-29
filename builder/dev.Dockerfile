# @file dev.Dockerfile
# @brief Development images: the stable toolchain with the project's tools,
#        and on top of it the pinned nightly used for fuzzing.
# @author Santiago Caicedo
# @date 2026-12-24
# @since 0.1.0
# @copyright Apache-2.0

FROM rust:1.100.1-slim-trixie@sha256:ad7ede69a91f2774ba938f9beeb7971568f056854f269b7be7b27cfb4d72062e AS stable

# The base image is pinned by digest, and apt installs the packages of the same
# day, so their versions are not written here (docs/adr/0044).
COPY debian-snapshot.sh /opt/tailjump/
RUN /opt/tailjump/debian-snapshot.sh

# git is here because cargo-deny clones the advisory database with it.
# hadolint ignore=DL3008
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl git xz-utils \
    && rm -rf /var/lib/apt/lists/*

RUN rustup component add rustfmt clippy llvm-tools \
    && rustup target add x86_64-unknown-none x86_64-unknown-linux-musl

COPY install-tool.sh tools.lock /opt/tailjump/
RUN /opt/tailjump/install-tool.sh cargo-nextest cargo-deny cargo-vet cargo-llvm-cov cargo-auditable cargo-semver-checks

# What building Unicorn needs besides the C compiler of the base image. It is
# one of the two reference processors of the differential tests, and nothing
# that is published contains it (docs/adr/0005). libclang reads its C headers to
# generate the bindings.
# hadolint ignore=DL3008
RUN apt-get update \
    && apt-get install -y --no-install-recommends cmake libclang1 libclang-common-19-dev make pkg-config \
    && rm -rf /var/lib/apt/lists/*

# Containers run as an arbitrary uid on a read-only root: the registry lives in
# a volume and anything written to HOME goes to the tmpfs.
ENV CARGO_HOME=/cargo HOME=/tmp

FROM stable AS nightly

# libFuzzer is C++ and is compiled together with every fuzz target.
# hadolint ignore=DL3008
RUN apt-get update \
    && apt-get install -y --no-install-recommends g++ \
    && rm -rf /var/lib/apt/lists/*

RUN rustup toolchain install nightly-2026-12-18 --profile minimal --no-self-update \
    && /opt/tailjump/install-tool.sh cargo-fuzz

# The prebuilt cargo-fuzz is a musl binary and takes its own target as the
# default, so fuzzing commands pass --target x86_64-unknown-linux-gnu.
ENV RUSTUP_TOOLCHAIN=nightly-2026-12-18
