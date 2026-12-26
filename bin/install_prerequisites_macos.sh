#!/bin/bash
set -Eeuo pipefail

echo "----- install prerequisite packages -----"
export HOMEBREW_NO_INSTALLED_DEPENDENTS_CHECK=true
brew update
brew install bash jq

# Homebrew's mitmproxy is arm64-only: on x86_64 we install it from PyPI (universal2 wheels).
if [[ "$(uname -m)" == "arm64" ]]; then
    brew install mitmproxy
else
    echo "----- install mitmproxy -----"
    venv_dir="${MITMPROXY_VENV_DIR:-$HOME/.mitmproxy-venv}"
    python3 -m venv "${venv_dir}"
    "${venv_dir}/bin/pip" install --quiet mitmproxy
    ln -sf "${venv_dir}/bin/mitmproxy" "${venv_dir}/bin/mitmdump" "${venv_dir}/bin/mitmweb" "$(brew --prefix)/bin"
fi
mitmdump --version
