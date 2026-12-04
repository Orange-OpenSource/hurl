#!/bin/bash
set -Eeuo pipefail

venv_dir="${MITMPROXY_VENV_DIR:-/opt/mitmproxy}"
install_dir="${MITMPROXY_INSTALL_DIR:-/usr/local/bin}"

echo "----- install mitmproxy -----"

# mitmproxy imports `compression.zstd`, whose native `_zstd` module is packaged separately on Alpine.
# mitmproxy-rs is built from source and requires cargo.
apk add --quiet python3 python3-dev python3-zstd cargo

python3 -m venv "${venv_dir}"
pip="${venv_dir}/bin/pip"
python="${venv_dir}/bin/python3"
"${pip}" install --quiet --upgrade pip

# mitmproxy-rs depends on mitmproxy-linux (only used for local redirect mode) which has no musl wheel and
# requires bpf-linker to be built from source: we skip it by installing mitmproxy and mitmproxy-rs without
# their dependencies, then install mitmproxy's remaining dependencies.
"${pip}" install --quiet --no-deps mitmproxy
mitmproxy_rs_req=$("${python}" -c "
from importlib.metadata import requires
print(next(r for r in requires('mitmproxy') if r.startswith('mitmproxy-rs')))
")

# mitmproxy-rs has no musl wheel and is built from source: we disable LTO to reduce build time and memory,
# and enable the `docs` feature, whose only effect is to skip importing mitmproxy_linux at module load.
CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 MATURIN_PEP517_ARGS="--features docs" \
    "${pip}" install --quiet --no-deps "${mitmproxy_rs_req}"

requirements=$(mktemp)
"${python}" -c "
from importlib.metadata import requires
from pip._vendor.packaging.requirements import Requirement
for r in map(Requirement, requires('mitmproxy')):
    if r.name != 'mitmproxy-rs' and (r.marker is None or r.marker.evaluate()):
        print(r)
" > "${requirements}"
"${pip}" install --quiet --requirement "${requirements}"
rm -f "${requirements}"

ln -sf "${venv_dir}/bin/mitmproxy" "${venv_dir}/bin/mitmdump" "${venv_dir}/bin/mitmweb" "${install_dir}"
mitmdump --version
