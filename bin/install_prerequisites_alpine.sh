#!/bin/bash
set -Eeuo pipefail

echo "----- install prerequisite packages -----"
apk update --quiet
apk add --quiet \
    bash \
    sudo \
    netcat-openbsd \
    curl \
    curl-dev \
    build-base \
    libidn2 \
    libffi-dev \
    libxml2-dev \
    libxml2-utils \
    openssl-dev \
    python3 \
    python3-dev \
    cargo \
    jq

# libxml crate >= 0.3.4 uses bindgen
apk add --quiet clang-dev

# Alpine >= 3.25 mitmproxy package depends on an outdated py3-mitmproxy-rs, so we install a patched mitmproxy.
# TODO: revert to the Alpine mitmproxy package (`apk add mitmproxy`) as soon as py3-mitmproxy-rs is updated.
# See <https://gitlab.alpinelinux.org/alpine/aports/-/work_items/18624>
alpine_version=$(cut -d. -f1,2 /etc/alpine-release)
alpine_major=${alpine_version%%.*}
alpine_minor=${alpine_version#*.}
alpine_minor=${alpine_minor%%_*}
if (( alpine_major > 3 || (alpine_major == 3 && alpine_minor >= 25) )); then
    "$(dirname "$0")"/install_patch_mitmproxy_alpine.sh
else
    apk add --quiet mitmproxy
fi
