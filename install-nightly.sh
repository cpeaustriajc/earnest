#!/bin/sh
set -eu

NIGHTLY_VERSION="v0.4.0-nightly"
INSTALL_SCRIPT_URL="https://raw.githubusercontent.com/cpeaustriajc/earnest/main/install.sh"

command -v curl >/dev/null 2>&1 || { echo "earnest install: curl is needed to download earnest" >&2; exit 1; }
EARNEST_VERSION=${EARNEST_VERSION:-$NIGHTLY_VERSION}
export EARNEST_VERSION
curl --fail --silent --show-error --location "$INSTALL_SCRIPT_URL" | sh
