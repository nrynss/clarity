#!/usr/bin/env bash
# Checks deploy.sh's dry run, offline:
#
#   brain/deploy/check.sh
#
# 1. A dry run of every step exits 0 and prints each step's plan.
# 2. It calls no gcloud: a gcloud that records every call is first on PATH,
#    and it must record nothing.
# 3. The project id is in no line of the output.
# 4. A missing setting and an unfilled placeholder are refused, by name.
# 5. The plan's job runs the cloud backends: it sets the four cloud
#    variables, sets no directory variable and mounts no volume.
# 6. No other file in this directory holds a service account address or a
#    region. Only file names are printed, never a match. (A literal project,
#    model id or credential path is the gate's to catch: brain/tests/constants.rs
#    reads every file under brain/.)
#
# Every value below is invented. Nothing here reads the real environment.

set -uo pipefail

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P) || exit 1
repo_root=$(CDPATH= cd -- "$script_dir/../.." && pwd -P) || exit 1
work=$(mktemp -d) || exit 1
trap 'rm -rf "$work"' EXIT

failures=0
ok() { printf '  ok    %s\n' "$1"; }
bad() {
    printf '  FAIL  %s\n' "$1"
    failures=$((failures + 1))
}

mkdir "$work/bin"
cat >"$work/bin/gcloud" <<EOF
#!/bin/sh
echo called >>"$work/gcloud-calls"
exit 1
EOF
chmod +x "$work/bin/gcloud"

all_steps="apis identity storage image job context status schedule execute teardown"

# The task timeout the shipped example sets. The positive dry run below uses
# it, so an example below the bound deploy.sh enforces fails here, at the
# gate, rather than on a live deploy.
example_timeout=$(sed -n "s/^export CLARITY_BRAIN_DEPLOY_TASK_TIMEOUT_SECONDS='\([0-9][0-9]*\)'$/\1/p" "$script_dir/env.example")

settings() {
    env -i PATH="$work/bin:$PATH" HOME="$work" \
        CLARITY_GCP_PROJECT=dry-run-check-project \
        CLARITY_BRAIN_LOCATION=check-location \
        CLARITY_BRAIN_DISTILLER_MODEL=check-distiller \
        CLARITY_BRAIN_TRIAGE_MODEL=check-triage \
        CLARITY_BRAIN_RC_PACK_PARAMETER=check_pack \
        CLARITY_BRAIN_RC_VERSION_PARAMETER=check_version \
        CLARITY_BRAIN_MAX_USD_PER_RUN=2 \
        CLARITY_BRAIN_MAX_OUTPUT_TOKENS=65536 \
        CLARITY_BRAIN_MAX_SUBMISSIONS_PER_RUN=50 \
        CLARITY_BRAIN_FIRESTORE_COLLECTION=check_subs \
        CLARITY_BRAIN_CONSUMED_COLLECTION=check_consumed \
        CLARITY_BRAIN_STORAGE_BUCKET=check-brain-records \
        CLARITY_BRAIN_RECORD_PREFIX=records/ \
        CLARITY_BRAIN_DEPLOY_REGION=check-region1 \
        CLARITY_BRAIN_DEPLOY_JOB=check-brain \
        CLARITY_BRAIN_DEPLOY_REPOSITORY=check-repository \
        CLARITY_BRAIN_DEPLOY_SERVICE_ACCOUNT=check-brain-run \
        CLARITY_BRAIN_DEPLOY_BUILD_SERVICE_ACCOUNT=check-build \
        CLARITY_BRAIN_DEPLOY_BUCKET_LOCATION=check-region1 \
        "CLARITY_BRAIN_DEPLOY_TASK_TIMEOUT_SECONDS=$example_timeout" \
        CLARITY_BRAIN_DEPLOY_SCHEDULE='15 3 * * *' \
        CLARITY_BRAIN_DEPLOY_SCHEDULE_TIME_ZONE=Etc/UTC \
        CLARITY_BRAIN_DEPLOY_SCHEDULER_SERVICE_ACCOUNT=check-brain-schedule \
        "$@"
}

printf 'deploy.sh dry run\n'

# shellcheck disable=SC2086
settings "$script_dir/deploy.sh" $all_steps >"$work/out" 2>"$work/err"
rc=$?
if [ "$rc" -eq 0 ]; then ok "every step's dry run exits 0"; else
    bad "the dry run exited $rc"
    sed 's/^/        /' "$work/err"
fi

for s in $all_steps; do
    if grep -q "^==> $s:" "$work/out"; then ok "plans $s"; else bad "no plan for $s"; fi
done

if [ -e "$work/gcloud-calls" ]; then bad "the dry run called gcloud"; else ok "gcloud was never called"; fi

if grep -q -F dry-run-check-project "$work/out" "$work/err"; then
    bad "the project id is in the output"
else
    ok "the project id is in no line of the output"
fi

for want in 'gcloud services enable' 'service-accounts create' 'buckets create' \
    'builds submit' 'run jobs replace' 'maxRetries: 0' 'scheduler jobs pause' \
    'check-distiller' 'check_pack' 'CLARITY_BRAIN_FIRESTORE_COLLECTION' \
    'CLARITY_BRAIN_CONSUMED_COLLECTION' 'CLARITY_BRAIN_STORAGE_BUCKET' \
    'check_subs' 'check_consumed' 'check-brain-records' 'records/' \
    'DRY RUN complete'; do
    if grep -q -F -- "$want" "$work/out"; then ok "the plan holds: $want"; else bad "the plan lacks: $want"; fi
done

# The job runs the cloud backends: no state volume is mounted into it, and
# it sets no directory variables.
if grep -q -E 'gcsfuse|volumeMounts' "$work/out"; then
    bad "the job mounts a volume"
else
    ok "no volume is mounted into the job"
fi
for gone in 'CLARITY_BRAIN_SUBMISSIONS_DIR' 'CLARITY_BRAIN_RECORD_DIR'; do
    if grep -q -F -- "$gone" "$work/out"; then
        bad "the job sets the directory variable $gone"
    else
        ok "the job sets no $gone"
    fi
done

if grep -q -F '_BUILD_IDENTITY=projects/' "$work/out"; then
    ok "the build identity is passed to cloudbuild.yaml"
else
    bad "the build identity is not passed to cloudbuild.yaml"
fi

if grep -q '@@' "$work/out"; then bad "an unfilled @@ placeholder is in the plan"; else ok "every job.yaml placeholder is filled"; fi

# The default set stops short of anything that spends or arms a trigger.
settings "$script_dir/deploy.sh" >"$work/default" 2>&1
if grep -q -E '^==> (schedule|execute|teardown):' "$work/default"; then
    bad "the default steps include schedule, execute or teardown"
else
    ok "the default steps are deploy-only (no schedule, no execute, no teardown)"
fi

for missing in CLARITY_BRAIN_STORAGE_BUCKET CLARITY_BRAIN_FIRESTORE_COLLECTION; do
    settings env -u "$missing" "$script_dir/deploy.sh" >"$work/missing" 2>&1
    if [ $? -eq 2 ] && grep -q "$missing is not set" "$work/missing"; then
        ok "a missing setting is refused by name: $missing"
    else
        bad "a missing setting was not refused: $missing"
    fi
done

for var in CLARITY_BRAIN_DISTILLER_MODEL CLARITY_BRAIN_STORAGE_BUCKET CLARITY_BRAIN_RECORD_PREFIX; do
    settings env "$var"='<...>' "$script_dir/deploy.sh" >"$work/placeholder" 2>&1
    if [ $? -eq 2 ] && grep -q "$var still holds a placeholder" "$work/placeholder"; then
        ok "an unfilled placeholder is refused by name: $var"
    else
        bad "an unfilled placeholder was not refused: $var"
    fi
done

if [ -e "$work/gcloud-calls" ]; then bad "a refused run called gcloud"; else ok "no run above called gcloud"; fi

# The image's build context carries every workspace member (issue #24). Cargo
# loads every member's manifest even when building one package with -p, so a
# member the context leaves out stops the build before it compiles anything.
printf 'the image build context\n'
context_line=$(sed -n 's/^context_paths="\(.*\)"$/\1/p' "$script_dir/deploy.sh")
if [ -n "$context_line" ]; then
    ok "deploy.sh names the image's context paths"
else
    bad "deploy.sh names no context_paths line"
fi
members=$(sed -n 's/^members *= *\[\(.*\)\].*$/\1/p' "$repo_root/Cargo.toml" |
    tr ',' '\n' | sed -n 's/^ *"\([^"]*\)" *$/\1/p')
if [ -n "$members" ]; then
    ok "Cargo.toml names the workspace members"
else
    bad "Cargo.toml names no members line"
fi
for member in $members; do
    case " $context_line " in
        *" $member "*) ok "the image context carries the workspace member $member" ;;
        *) bad "the image context omits the workspace member $member" ;;
    esac
done

# One run makes two model calls (triage, then distil), each on the lab's HTTP
# client, so the task timeout must outlive both plus a margin for the gate and
# the record. deploy.sh reads HTTP_TIMEOUT from lab/src/http.rs and refuses a
# value that is not above the bound; the shipped example must pass that same
# refusal, and job.yaml must take the value from deploy.sh.
printf 'the task timeout\n'
http_timeout=$(sed -n 's/^pub const HTTP_TIMEOUT: Duration = Duration::from_secs(\([0-9*+ ]*\)).*$/\1/p' "$repo_root/lab/src/http.rs" |
    tr -d '[:space:]')
case "$http_timeout" in
    "" | *[!0-9*+]*) bad "lab/src/http.rs does not spell HTTP_TIMEOUT as Duration::from_secs(<numbers, * and + only>)"
        http_timeout=0 ;;
esac
http_timeout=$((http_timeout))
task_floor=$((2 * http_timeout + 300))
above_floor=$((task_floor + 1))
ok "the task timeout bound is $task_floor seconds (2 * $http_timeout + 300)"
if [ -n "$example_timeout" ]; then
    ok "env.example sets the example task timeout"
else
    bad "env.example sets no example task timeout"
fi
if grep -q 'timeoutSeconds: "@@TASK_TIMEOUT_SECONDS@@"' "$script_dir/job.yaml"; then
    ok "job.yaml takes the task timeout from deploy.sh"
else
    bad "job.yaml does not take the task timeout from deploy.sh"
fi
# The bound must come from the call timeout, not from a number that happens to
# be large enough today: a revert to a magic number would ignore a longer
# HTTP_TIMEOUT and let a run be stopped mid-call.
if grep -q 'HTTP_TIMEOUT' "$script_dir/deploy.sh" &&
    grep -q 'lab/src/http.rs' "$script_dir/deploy.sh"; then
    ok "deploy.sh reads the call timeout from lab/src/http.rs"
else
    bad "deploy.sh does not read the call timeout from lab/src/http.rs"
fi
if grep -q -F 'task_floor=$((2 * call_timeout + 300))' "$script_dir/deploy.sh"; then
    ok "deploy.sh derives the bound as 2 * call_timeout + 300"
else
    bad "deploy.sh does not derive the bound as 2 * call_timeout + 300"
fi
settings env CLARITY_BRAIN_DEPLOY_TASK_TIMEOUT_SECONDS=1 \
    "$script_dir/deploy.sh" >"$work/timeout" 2>&1
if [ $? -ne 0 ] && grep -q 'CLARITY_BRAIN_DEPLOY_TASK_TIMEOUT_SECONDS' "$work/timeout"; then
    ok "a task timeout below the two model calls is refused by name"
else
    bad "a task timeout below the two model calls was not refused"
fi
# The boundary: the derived floor itself is refused, one second more accepted
# and rendered, so the check fails if deploy.sh's bound is weaker than this
# file's.
settings env CLARITY_BRAIN_DEPLOY_TASK_TIMEOUT_SECONDS="$task_floor" \
    "$script_dir/deploy.sh" >"$work/timeout-floor" 2>&1
if [ $? -ne 0 ] && grep -q 'CLARITY_BRAIN_DEPLOY_TASK_TIMEOUT_SECONDS' "$work/timeout-floor"; then
    ok "the bound itself ($task_floor s) is refused by name"
else
    bad "the bound itself ($task_floor s) was not refused by name"
fi
settings env CLARITY_BRAIN_DEPLOY_TASK_TIMEOUT_SECONDS="$above_floor" \
    "$script_dir/deploy.sh" job >"$work/timeout-above" 2>&1
if [ $? -eq 0 ] && grep -q -F "timeoutSeconds: \"$above_floor\"" "$work/timeout-above"; then
    ok "one second above the bound ($above_floor s) is accepted and rendered"
else
    bad "one second above the bound ($above_floor s) was not accepted"
fi

printf 'nothing hard-coded under brain/deploy (file names only)\n'
# brain/tests/constants.rs already fails the gate on a literal project in a
# resource path, a model id or a credential path anywhere under brain/, this
# directory included. These two are what it does not look for. This file is
# left out: it has to spell the patterns.
p_address='[a-z0-9-]+@[a-z][a-z0-9-]+\.iam\.gserviceaccount\.com'
p_region='\b(us|europe|asia|australia|northamerica|southamerica|me|africa)-[a-z]+[0-9]\b'
before=$failures
for pattern in "$p_address" "$p_region"; do
    hits=$(grep -r -l -i -E --exclude=check.sh -- "$pattern" "$script_dir")
    if [ -n "$hits" ]; then
        bad "a hard-coded value in:"
        printf '%s\n' "$hits" | sed 's/^/        /'
    fi
done
[ "$failures" -ne "$before" ] || ok "no service account address and no region"

if [ "$failures" -eq 0 ]; then
    printf 'deploy.sh dry run: all checks passed\n'
else
    printf 'deploy.sh dry run: %s check(s) FAILED\n' "$failures"
    exit 1
fi
