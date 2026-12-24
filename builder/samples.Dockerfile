# @file samples.Dockerfile
# @brief Image that compiles the test samples and packs them with several
#        pinned UPX releases.
# @author Santiago Caicedo
# @date 2026-12-24
# @since 0.1.0
# @copyright Apache-2.0

FROM alpine:3.25.1@sha256:deacde40308b959536d03736c06b3d40e090189155a25fe244ec5c606cf9dc2e

COPY install-tool.sh tools.lock /opt/tailjump/

# curl is only needed while downloading. Alpine drops old package versions, so
# they are not pinned.
# hadolint ignore=DL3018
RUN apk add --no-cache build-base nasm \
    && apk add --no-cache --virtual .fetch curl \
    && for version in 3.96 4.2.4 5.0.0 5.3.1; do \
        /opt/tailjump/install-tool.sh --dest "/opt/upx/$version" "upx-$version" || exit 1; \
    done \
    && apk del .fetch

ENV HOME=/tmp
