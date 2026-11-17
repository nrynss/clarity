#!/usr/bin/env bash
# Clarity judge-visit telemetry: print APK downloads and repository traffic, and keep
# a local snapshot of the traffic history (task T8.7). Counts only: no name, no device id.
#
# Usage:
#   tools/visits.sh              fetch downloads + traffic, print counts, update the snapshot
#   tools/visits.sh --help       this text
#
# Configuration — environment only, nothing hard-coded in this file:
#   CLARITY_GITHUB_REPO       owner/name of the repository (required unless fixtures are used)
#   CLARITY_GITHUB_API        API base, default https://api.github.com (set for a local stub)
#   CLARITY_GITHUB_TOKEN      token for a private repo; else GITHUB_TOKEN; else the keyring
#                             entry `service github account clarity`. A token is sent in a
#                             header and is never printed, logged or written to disk here.
#   CLARITY_VISITS_SNAPSHOT   snapshot path, default $HOME/.local/share/clarity/visits-snapshot.json
#                             (outside the repository: never commit it; if you move it inside
#                             the tree, add it to .gitignore yourself).
#   CLARITY_VISITS_FIXTURES   directory with releases.json, views.json, clones.json. When set,
#                             no network call is made at all — this is the offline mode used
#                             to demonstrate the script against a fake GitHub API.
#
# What it prints:
#   * APK downloads: the sum of download_count over the .apk assets of the latest release.
#   * Repository views and clones: count and uniques from the traffic API. GitHub keeps only
#     14 days, so each run records that day's counts in the snapshot file, keyed by UTC date
#     (a rerun on the same day replaces that day's record). The file holds integers and dates
#     only. Nothing in it identifies a person or a device.
#
# Video views are NOT fetched here: read them from YouTube Studio by hand. See docs/telemetry.md.

set -euo pipefail
umask 077

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P) || exit 1
repo_root=$(CDPATH= cd -- "$script_dir/.." && pwd -P) || exit 1
cd "$repo_root" || exit 1

step() { printf '\n==> %s\n' "$1"; }
note() { printf '    %s\n' "$1"; }
fail() {
    printf '\nVISITS FAILED: %s\n' "$1" >&2
    exit 1
}
usage() {
    awk 'NR == 1 { next } /^#/ { sub(/^# ?/, ""); print; next } { exit }' "$0"
}

case "${1:-}" in
    -h | --help) usage; exit 0 ;;
    "") ;;
    *) fail "unknown argument '$1' (see --help)" ;;
esac

command -v jq >/dev/null 2>&1 || fail "jq is required to read the API responses"

api=${CLARITY_GITHUB_API:-https://api.github.com}
api=${api%/}
repo=${CLARITY_GITHUB_REPO:-}
fixtures=${CLARITY_VISITS_FIXTURES:-}
snapshot=${CLARITY_VISITS_SNAPSHOT:-$HOME/.local/share/clarity/visits-snapshot.json}
token=${CLARITY_GITHUB_TOKEN:-${GITHUB_TOKEN:-}}

if [ -z "$fixtures" ]; then
    [[ $repo =~ ^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$ ]] ||
        fail "set CLARITY_GITHUB_REPO to owner/name (or use CLARITY_VISITS_FIXTURES for offline mode)"
    command -v curl >/dev/null 2>&1 || fail "curl is required for a live call"
    if [ -z "$token" ] && command -v secret-tool >/dev/null 2>&1; then
        token=$(secret-tool lookup service github account clarity 2>/dev/null || true)
    fi
else
    [ -d "$fixtures" ] || fail "CLARITY_VISITS_FIXTURES is not a directory: $fixtures"
fi

today=$(date -u +%F)

# fetch <api path> <fixture file name> — prints the raw JSON to stdout. A token, when
# needed, goes only into a curl header; it is never echoed, even on failure.
fetch() {
    local path=$1 file=$2
    if [ -n "$fixtures" ]; then
        [ -f "$fixtures/$file" ] || fail "fixture file missing: $fixtures/$file"
        cat "$fixtures/$file"
        return
    fi
    local -a headers=(-H 'Accept: application/vnd.github+json' -H 'X-GitHub-Api-Version: 2022-11-28')
    if [ -n "$token" ]; then
        headers+=(-H "Authorization: Bearer $token")
    fi
    curl -fsS --max-time 20 "${headers[@]}" "$api$path"
}

json_int() {
    printf '%s' "$2" | jq -er --arg field "$1" \
        'if type == "object" and (.[$field] | type == "number") then .[$field] else error("no numeric field " + $field) end'
}

step "APK downloads (latest release)"
if [ -n "$fixtures" ]; then
    note "source: fixtures in $fixtures (no network call)"
else
    note "repository: $repo"
fi
releases=$(fetch "/repos/$repo/releases/latest" releases.json) || fail "could not read the latest release"
downloads=$(
    printf '%s' "$releases" | jq -er \
        'if type == "object" and (.assets | type == "array") then
            ([.assets[] | select((.name // "") | test("\\.apk$"; "i")) | (.download_count // 0)] | add) // 0
         else error("no assets array in release") end'
) || fail "the release response had no asset download counts"
[[ $downloads =~ ^[0-9]+$ ]] || fail "download count is not an integer"
note "apk_downloads (all .apk assets): $downloads"

step "Repository traffic (GitHub keeps 14 days)"
views_json=$(fetch "/repos/$repo/traffic/views" views.json) || fail "could not read the views traffic"
clones_json=$(fetch "/repos/$repo/traffic/clones" clones.json) || fail "could not read the clones traffic"
views=$(json_int count "$views_json") || fail "the views response had no count"
views_uniques=$(json_int uniques "$views_json") || fail "the views response had no uniques"
clones=$(json_int count "$clones_json") || fail "the clones response had no count"
clones_uniques=$(json_int uniques "$clones_json") || fail "the clones response had no uniques"
note "views: $views (uniques: $views_uniques)"
note "clones: $clones (uniques: $clones_uniques)"

step "Snapshot"
parent=$(dirname -- "$snapshot")
mkdir -p -- "$parent"
if [ -f "$snapshot" ] && jq -e 'type == "array"' "$snapshot" >/dev/null 2>&1; then
    existing=$(cat "$snapshot")
else
    existing='[]'
fi
tmp=$(mktemp "$parent/.visits.XXXXXX")
printf '%s' "$existing" | jq \
    --arg date "$today" \
    --argjson apk_downloads "$downloads" \
    --argjson views "$views" \
    --argjson views_uniques "$views_uniques" \
    --argjson clones "$clones" \
    --argjson clones_uniques "$clones_uniques" \
    'map(select(.date != $date)) +
     [{date: $date, apk_downloads: $apk_downloads, views: $views,
       views_uniques: $views_uniques, clones: $clones, clones_uniques: $clones_uniques}] |
     sort_by(.date)' >"$tmp"
mv -- "$tmp" "$snapshot"
chmod 600 -- "$snapshot"
note "recorded $today in $snapshot"
note "days kept: $(jq 'length' "$snapshot") (integers and dates only; never commit this file)"
