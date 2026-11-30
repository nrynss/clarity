#!/usr/bin/env bash
# Offline tests for tools/visits.sh (issue #16): the snapshot files each day of
# GitHub's 14-day traffic window under that day's own date, and the token never
# reaches curl's argument list.
#
# Run from anywhere:   bash tools/test_visits.sh
#
# No network call is made: the snapshot cases read fixture files through
# CLARITY_VISITS_FIXTURES, and the token case puts a fake curl first on PATH
# that records its arguments and the --config file it was given. The token in
# that case is invented and is only ever a temp file's content.

set -uo pipefail

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P) || exit 1
visits=$script_dir/visits.sh
if [ ! -f "$visits" ]; then
    printf 'test_visits: missing %s\n' "$visits" >&2
    exit 1
fi
if ! command -v jq >/dev/null 2>&1; then
    printf 'test_visits: skipped (no jq)\n'
    exit 0
fi

tmp=$(mktemp -d "${TMPDIR:-/tmp}/clarity-test-visits.XXXXXX") || exit 1
trap 'rm -rf "$tmp"' EXIT

fails=0
checks=0
# checks counts every check attempted, pass or fail, so a failing run reports
# "N of M" with M the real total and not just the passes.
fail() {
    printf 'FAIL: %s\n' "$1" >&2
    fails=$((fails + 1))
    checks=$((checks + 1))
}
ok() { checks=$((checks + 1)); }
expect_jq() { # name filter file
    if jq -e "$2" "$3" >/dev/null 2>&1; then ok; else fail "$1"; fi
}

fx=$tmp/fixtures
mkdir -p "$fx" || exit 1
cat >"$fx/releases.json" <<'JSON'
{
  "assets": [
    {"name": "clarity-debug.apk", "download_count": 6},
    {"name": "release-notes.txt", "download_count": 99}
  ]
}
JSON

# 14 days of traffic with every view on one day. The top-level count is the
# window total, not that day's figure; the per-day array is the real history.
cat >"$fx/views.json" <<'JSON'
{
  "count": 10,
  "uniques": 4,
  "views": [
    {"timestamp": "2026-11-17T00:00:00Z", "count": 10, "uniques": 4},
    {"timestamp": "2026-11-18T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-19T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-20T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-21T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-22T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-23T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-24T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-25T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-26T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-27T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-28T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-29T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-30T00:00:00Z", "count": 0, "uniques": 0}
  ]
}
JSON
cat >"$fx/clones.json" <<'JSON'
{
  "count": 7,
  "uniques": 3,
  "clones": [
    {"timestamp": "2026-11-17T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-18T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-19T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-20T00:00:00Z", "count": 7, "uniques": 3},
    {"timestamp": "2026-11-21T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-22T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-23T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-24T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-25T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-26T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-27T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-28T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-29T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-30T00:00:00Z", "count": 0, "uniques": 0}
  ]
}
JSON

snap=$tmp/snapshot.json
today=$(date -u +%F)
window='.[] | select(.date >= "2026-11-17" and .date <= "2026-11-30")'

run_visits() { # fixtures snapshot [extra env assignments...]
    local fixtures=$1 snapshot=$2
    shift 2
    env HOME="$tmp/home" CLARITY_VISITS_FIXTURES="$fixtures" CLARITY_VISITS_SNAPSHOT="$snapshot" "$@" \
        "$visits" >"$tmp/out" 2>"$tmp/err"
}

if ! run_visits "$fx" "$snap"; then
    fail "the fixture run failed: $(cat "$tmp/err")"
else
    ok
    # One record per day of the window, with the traffic on its own day.
    expect_jq "one record per day of the window" "[$window] | length == 14" "$snap"
    expect_jq "the traffic day holds its own count" "[$window | select(.date == \"2026-11-17\") | .views] == [10]" "$snap"
    expect_jq "the traffic day holds its own uniques" "[$window | select(.date == \"2026-11-17\") | .views_uniques] == [4]" "$snap"
    expect_jq "a quiet day holds zero" "[$window | select(.date == \"2026-11-18\") | .views] == [0]" "$snap"
    expect_jq "summing the days gives the real total" "[$window | .views] | add == 10" "$snap"
    expect_jq "clone traffic lands on its own day" "[$window | select(.date == \"2026-11-20\") | .clones] == [7]" "$snap"
    expect_jq "summing clone days gives the real total" "[$window | .clones] | add == 7" "$snap"
    # The window totals are kept, clearly named, on the run's own day.
    expect_jq "today's record keeps the 14-day views total" \
        "[.[] | select(.date == \"$today\") | .views_14d] == [10]" "$snap"
    expect_jq "today's record keeps the 14-day views uniques" \
        "[.[] | select(.date == \"$today\") | .views_14d_uniques] == [4]" "$snap"
    expect_jq "today's record keeps the 14-day clones total" \
        "[.[] | select(.date == \"$today\") | .clones_14d] == [7]" "$snap"
    expect_jq "today's record keeps the APK download total" \
        "[.[] | select(.date == \"$today\") | .apk_downloads] == [6]" "$snap"
    if [ "$(find "$snap" -perm 600 -print)" = "$snap" ]; then ok; else fail "the snapshot is not mode 600"; fi
fi

# A later run merges the newer per-day figures, overwrites the days it repeats
# and leaves the other days alone; no record is duplicated.
fx2=$tmp/fixtures2
mkdir -p "$fx2" || exit 1
cp "$fx/releases.json" "$fx2/releases.json"
cat >"$fx2/views.json" <<'JSON'
{
  "count": 13,
  "uniques": 5,
  "views": [
    {"timestamp": "2026-11-17T00:00:00Z", "count": 10, "uniques": 4},
    {"timestamp": "2026-11-18T00:00:00Z", "count": 3, "uniques": 1},
    {"timestamp": "2026-11-19T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-20T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-21T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-22T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-23T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-24T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-25T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-26T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-27T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-28T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-29T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-30T00:00:00Z", "count": 0, "uniques": 0}
  ]
}
JSON
cat >"$fx2/clones.json" <<'JSON'
{
  "count": 9,
  "uniques": 4,
  "clones": [
    {"timestamp": "2026-11-17T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-18T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-19T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-20T00:00:00Z", "count": 7, "uniques": 3},
    {"timestamp": "2026-11-21T00:00:00Z", "count": 2, "uniques": 1},
    {"timestamp": "2026-11-22T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-23T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-24T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-25T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-26T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-27T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-28T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-29T00:00:00Z", "count": 0, "uniques": 0},
    {"timestamp": "2026-11-30T00:00:00Z", "count": 0, "uniques": 0}
  ]
}
JSON

if ! run_visits "$fx2" "$snap"; then
    fail "the second fixture run failed: $(cat "$tmp/err")"
else
    ok
    expect_jq "a repeated day is overwritten" "[$window | select(.date == \"2026-11-18\") | .views] == [3]" "$snap"
    expect_jq "an untouched day is kept" "[$window | select(.date == \"2026-11-17\") | .views] == [10]" "$snap"
    expect_jq "the days still sum to the new total" "[$window | .views] | add == 13" "$snap"
    expect_jq "clone days merge too" "[$window | .clones] | add == 9" "$snap"
    expect_jq "the window still has one record per day" "[$window] | length == 14" "$snap"
    expect_jq "today's 14-day total is refreshed" "[.[] | select(.date == \"$today\") | .views_14d] == [13]" "$snap"
fi

# A response with no per-day array is a malformed answer: fail clearly and
# leave the snapshot byte-unchanged, instead of filing the window total as a
# day again.
bad=$tmp/bad
mkdir -p "$bad" || exit 1
cp "$fx/releases.json" "$bad/releases.json"
printf '{"count": 10, "uniques": 4}\n' >"$bad/views.json"
cp "$fx/clones.json" "$bad/clones.json"
before=$(cksum "$snap")
if run_visits "$bad" "$snap"; then
    fail "a views response without a per-day array was accepted"
else
    ok
    if grep -q "views" "$tmp/err"; then ok; else fail "the malformed views failure does not name views"; fi
    if [ "$(cksum "$snap")" = "$before" ]; then ok; else fail "the failed run changed the snapshot"; fi
fi

# A record written before this fix holds window totals under views/clones. A
# later run renames them to their true meaning instead of leaving them where a
# reader would sum them as a day.
old=$tmp/old-snapshot.json
printf '[{"date":"2026-11-10","apk_downloads":3,"views":10,"views_uniques":4,"clones":7,"clones_uniques":3}]\n' >"$old"
if run_visits "$fx" "$old"; then
    ok
    expect_jq "an old window total is renamed" \
        '[.[] | select(.date == "2026-11-10") | .views_14d] == [10]' "$old"
    expect_jq "an old record keeps no daily views" \
        '[.[] | select(.date == "2026-11-10") | has("views")] == [false]' "$old"
    expect_jq "the migrated snapshot still gains the per-day entries" "[$window] | length == 14" "$old"
else
    fail "the migration run failed: $(cat "$tmp/err")"
fi

# The token travels in a --config file read from a pipe, never in curl's argv.
fakebin=$tmp/bin
mkdir -p "$fakebin" || exit 1
cat >"$fakebin/curl" <<'SH'
#!/usr/bin/env bash
set -u
url=
for a in "$@"; do url=$a; done
printf '%s\n' "$@" >"$CURL_ARGV"
while [ $# -gt 0 ]; do
    case "$1" in
        --config) shift; cat -- "$1" >"$CURL_CONFIG" ;;
    esac
    shift
done
case "$url" in
    */releases/latest) cat "$CURL_RELEASES" ;;
    */traffic/views) cat "$CURL_VIEWS" ;;
    */traffic/clones) cat "$CURL_CLONES" ;;
    *) printf 'fake curl: unexpected url %s\n' "$url" >&2; exit 2 ;;
esac
SH
chmod +x "$fakebin/curl"
token='invented-token-0123456789'
token_snap=$tmp/token-snapshot.json
if env HOME="$tmp/home" PATH="$fakebin:$PATH" \
    CURL_ARGV="$tmp/curl-argv" CURL_CONFIG="$tmp/curl-config" \
    CURL_RELEASES="$fx/releases.json" CURL_VIEWS="$fx/views.json" CURL_CLONES="$fx/clones.json" \
    CLARITY_GITHUB_REPO=owner/name CLARITY_GITHUB_API=https://api.example.invalid \
    CLARITY_GITHUB_TOKEN="$token" CLARITY_VISITS_SNAPSHOT="$token_snap" \
    "$visits" >"$tmp/token-out" 2>"$tmp/token-err"; then
    ok
    if grep -qF -- "$token" "$tmp/curl-argv"; then
        fail "the token is in curl's argument list"
    else
        ok
    fi
    if grep -q -- '--config' "$tmp/curl-argv"; then ok; else fail "curl was not given a --config file"; fi
    if grep -qF -- "Authorization: Bearer $token" "$tmp/curl-config"; then
        ok
    else
        fail "the Authorization header did not reach curl's config"
    fi
    if grep -qF -- "$token" "$tmp/token-out" "$tmp/token-err" "$token_snap"; then
        fail "the token appears in the output or the snapshot"
    else
        ok
    fi
else
    fail "the token run failed: $(cat "$tmp/token-err")"
fi

if [ "$fails" -ne 0 ]; then
    printf '\n%d of %d visits.sh checks failed\n' "$fails" "$checks" >&2
    exit 1
fi
printf '\nall %d visits.sh checks passed\n' "$checks"
