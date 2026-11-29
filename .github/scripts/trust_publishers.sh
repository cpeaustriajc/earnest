#!/usr/bin/env bash
set -euo pipefail

OWNER=cpeaustriajc
REPO=earnest
WORKFLOW=release.yml
ENVIRONMENT=release
API=https://crates.io/api/v1/trusted_publishing/github_configs
AGENT="earnest-release-setup"

: "${CRATES_IO_TOKEN:?set CRATES_IO_TOKEN to a crates.io API token}"

cd "$(git rev-parse --show-toplevel)"

crates=$(cargo metadata --format-version 1 --no-deps --locked |
  jq -r '.packages[] | select(.publish != []) | .name')
packages=$(jq -r .name packages/cli/package.json packages/model/package.json \
  packages/xstate/package.json packages/cli/platforms/*/package.json)

crate_has_publisher() {
  curl -sf -A "$AGENT" -H "Authorization: $CRATES_IO_TOKEN" "$API?crate=$1" |
    jq -e --arg o "$OWNER" --arg r "$REPO" --arg w "$WORKFLOW" --arg e "$ENVIRONMENT" \
      'any(.github_configs[]; .repository_owner == $o and .repository_name == $r
           and .workflow_filename == $w and .environment == $e)' >/dev/null
}

for crate in $crates; do
  if crate_has_publisher "$crate"; then
    echo "crates.io $crate: trusted publisher set already"
    continue
  fi
  body=$(jq -n --arg c "$crate" --arg o "$OWNER" --arg r "$REPO" --arg w "$WORKFLOW" --arg e "$ENVIRONMENT" \
    '{github_config: {crate: $c, repository_owner: $o, repository_name: $r, workflow_filename: $w, environment: $e}}')
  status=$(curl -s -o /dev/stderr -w '%{http_code}' -A "$AGENT" -X POST \
    -H "Authorization: $CRATES_IO_TOKEN" -H 'Content-Type: application/json' -d "$body" "$API")
  echo
  echo "crates.io $crate: HTTP $status"
done

for package in $packages; do
  if npm trust list "$package" --json 2>/dev/null |
    jq -se --arg r "$OWNER/$REPO" --arg w "$WORKFLOW" --arg e "$ENVIRONMENT" \
      'flatten | any(.[]; .repository == $r and .file == $w and .environment == $e
                         and (.permissions | index("createPackage")))' >/dev/null; then
    echo "npm $package: trusted publisher set already"
    continue
  fi
  npm trust github "$package" --repo "$OWNER/$REPO" --file "$WORKFLOW" \
    --env "$ENVIRONMENT" --allow-publish --yes
done
