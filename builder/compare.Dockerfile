# @file compare.Dockerfile
# @brief Image with the tools that tailjump is compared with, and only that:
#        nothing of it is in a release, and only `./dev.sh images compare` builds
#        it.
# @details The context is builder. Every tool is pinned with its sha256 in
#          tools.lock, and every package of Python in compare/requirements.txt.
#          docs/evaluation.md says what each one is for, and its license.
# @author Santiago Caicedo
# @date 2026-12-28
# @since 1.0.0
# @copyright Apache-2.0

# 3.11 is the last one that lief 0.12.3 has a wheel for, and upx-recovery-tool
# asks for that version.
FROM python:3.15-slim-trixie@sha256:0f67aa500f18586fe4e9bb124c4431661e28e5254fddab76027fc8b8fc751b8a AS base
# The packages of Debian are those of the day of this image (docs/adr/0044).
COPY debian-snapshot.sh /opt/tailjump/
RUN /opt/tailjump/debian-snapshot.sh

FROM base AS build
# hadolint ignore=DL3008
RUN apt-get update \
    && apt-get install -y --no-install-recommends curl gcc libc6-dev make xz-utils \
    && rm -rf /var/lib/apt/lists/*
COPY install-tool.sh tools.lock /opt/tailjump/
COPY compare /opt/requirements
RUN python -m venv --without-pip /opt/python \
    && pip install --no-cache-dir --no-deps --require-hashes --only-binary=:all: \
        -r /opt/requirements/build-requirements.txt \
    && pip wheel --no-cache-dir --no-deps --require-hashes --no-build-isolation \
        --wheel-dir /opt/wheels -r /opt/requirements/requirements.txt \
    && pip --python /opt/python/bin/python install --no-cache-dir --no-deps --no-index \
        /opt/wheels/*.whl
RUN /opt/tailjump/install-tool.sh --dest /opt/tools upx-recovery-tool upx-unpacker qiling \
    && /opt/tailjump/install-tool.sh --dest /opt/tools/bin yara-x qemu-x86_64 \
    && for version in 3.96 4.2.4 5.0.0 5.3.1; do \
        /opt/tailjump/install-tool.sh --dest "/opt/upx/$version" "upx-$version" || exit 1; \
    done \
    # The examples and the tests are not used.
    && rm -rf /opt/tools/qiling/examples /opt/tools/qiling/tests /opt/tools/qiling/docs
RUN /opt/tailjump/install-tool.sh --dest /src blink
WORKDIR /src/blink
RUN ./configure \
    && make -j "$(nproc)" o//blink/blink \
    && cp o//blink/blink /opt/tools/bin/

FROM base
# upx-recovery-tool asks libmagic what a file is.
# hadolint ignore=DL3008
RUN apt-get update \
    && apt-get install -y --no-install-recommends libmagic1t64 \
    && rm -rf /var/lib/apt/lists/*
COPY --from=build /opt/python /opt/python
COPY --from=build /opt/tools /opt/tools
COPY --from=build /opt/upx /opt/upx

ENV HOME=/tmp PYTHONDONTWRITEBYTECODE=1 PYTHONPATH=/opt/tools/qiling:/opt/tools/upx-unpacker \
    PATH=/opt/python/bin:/opt/tools/bin:/usr/local/bin:/usr/bin:/bin
