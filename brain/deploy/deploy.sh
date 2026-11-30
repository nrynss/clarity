#!/usr/bin/env bash
# Deploys the brain (clarity-brain) as a Cloud Run job, from a clean checkout.
#
#   brain/deploy/deploy.sh [--apply] [step ...]
#
# Without --apply this is a dry run: it checks the settings and the checkout,
# prints every command it would run and the job definition it would send, and
# calls nothing. No gcloud, no network, no credential. With --apply it runs
# the same commands in the same order.
#
# Steps. With none named, the first five run in this order:
#
#   apis       enable the APIs the deployment needs
#   identity   the brain's service account and its roles (no key is created)
#   storage    the records bucket the live run writes its record to
#   image      the Artifact Registry repository, then build and push the image
#              from the committed files of HEAD
#   job        the Cloud Run job, from job.yaml
#
# Named only, never part of the default set:
#
#   context    stage the image's build context into a new directory and print
#              its path (local, no cloud; for building the image by hand)
#   status     read-only: describe the job and list its executions
#   schedule   a Cloud Scheduler trigger, created paused. Resuming it lets
#              runs spend on their own: a decision, not a deploy step
#   execute    ONE LIVE RUN. It calls the distiller, spends up to
#              CLARITY_BRAIN_MAX_USD_PER_RUN and publishes a version that
#              passes the gate to the configured Remote Config parameters
#   teardown   remove what the steps above created, except the bucket
#
# Every setting comes from the environment: CLARITY_GCP_PROJECT from
# tools/env.sh, the rest from CLARITY_BRAIN_* (brain/deploy/env.example lists
# them). No project, region, account, model id or parameter value is built
# in: every one comes from the environment. (env.example carries
# placeholders and the user's approved US$2 ceiling.) The project id is never
# printed: wherever it would appear in this script's output, and in gcloud's,
# it is replaced by the text ${CLARITY_GCP_PROJECT}.
#
# The runbook is docs/brain.md, Deploying and Cutover.

set -uo pipefail

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P) || exit 1
repo_root=$(CDPATH= cd -- "$script_dir/../.." && pwd -P) || exit 1
cd "$repo_root" || exit 1

default_steps="apis identity storage image job"
known_steps="$default_steps context status schedule execute teardown"

apply=0
steps=""
for arg in "$@"; do
    case "$arg" in
        --apply) apply=1 ;;
        -h | --help)
            sed -n '2,/^$/s/^# \{0,1\}//p' "$0"
            exit 0
            ;;
        -*)
            printf 'deploy.sh: unknown option %s (see --help)\n' "$arg" >&2
            exit 2
            ;;
        *)
            case " $known_steps " in
                *" $arg "*) steps="$steps $arg" ;;
                *)
                    printf 'deploy.sh: unknown step %s (steps: %s)\n' "$arg" "$known_steps" >&2
                    exit 2
                    ;;
            esac
            ;;
    esac
done
[ -n "$steps" ] || steps=$default_steps

# --- output ------------------------------------------------------------------

project=${CLARITY_GCP_PROJECT:-}
project_shown='${CLARITY_GCP_PROJECT}'

# Replace the project id wherever it appears. Bash substitution, so the id is
# never part of a pattern another tool could echo.
mask() {
    if [ -n "$project" ]; then
        printf '%s' "${1//"$project"/$project_shown}"
    else
        printf '%s' "$1"
    fi
}

# gcloud's output, masked. It also names the project by its number (in
# operation ids and resource paths), which this script never learns, so any
# run of nine or more digits is replaced too. The operator's account (in an
# error or gcloud's default table) is replaced as well: AGENTS.md forbids
# printing it, and it is never needed here.
mask_stream() {
    local line
    while IFS= read -r line || [ -n "$line" ]; do
        line=$(mask "$line")
        while [[ $line =~ [A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,} ]]; do
            line=${line//"${BASH_REMATCH[0]}"/<account>}
        done
        while [[ $line =~ [0-9]{9,} ]]; do
            line=${line//"${BASH_REMATCH[0]}"/<number>}
        done
        printf '      %s\n' "$line"
    done
}

say() { printf '%s\n' "$(mask "$1")"; }
step() { printf '\n==> %s\n' "$1"; }
die() {
    printf '\ndeploy.sh: %s\n' "$(mask "$1")" >&2
    exit 1
}

# One command, shown with shell quoting.
shown() {
    local out="" a
    for a in "$@"; do
        case "$a" in
            *[!A-Za-z0-9_./:=@,+-]* | "") out="$out '${a//\'/\'\\\'\'}'" ;;
            *) out="$out $a" ;;
        esac
    done
    mask "${out# }"
}

# Print the command; with --apply, run it. gcloud's own output goes through
# the mask.
run() {
    printf '    $ %s\n' "$(shown "$@")"
    [ "$apply" -eq 1 ] || return 0
    "$@" 2>&1 | mask_stream
    return "${PIPESTATUS[0]}"
}

# The same, with stdout dropped: an IAM binding command prints the whole
# policy, every member of it included, and none of that belongs on a screen.
run_quiet() {
    printf '    $ %s\n' "$(shown "$@")"
    [ "$apply" -eq 1 ] || return 0
    "$@" 2>&1 >/dev/null | mask_stream
    return "${PIPESTATUS[0]}"
}

# True when the resource a describe command names is not there. A dry run
# asks nothing and assumes it is absent, so the plan shows its creation.
absent() {
    [ "$apply" -eq 1 ] || return 0
    ! "$@" >/dev/null 2>&1
}

# A binding can be refused for a few seconds after its service account is
# created. Try a few times before giving up.
bind() {
    local try
    for try in 1 2 3 4 5 6; do
        if run_quiet "$@"; then
            return 0
        fi
        [ "$apply" -eq 1 ] || return 0
        say "      (not accepted yet; trying again)"
        sleep 10
    done
    return 1
}

# --- settings ----------------------------------------------------------------

problems=""
problem() { problems="$problems  $1"$'\n'; }

# need <variable> <shape> <what it is>
need() {
    local var=$1 shape=$2 what=$3 value
    value=${!var:-}
    if [ -z "$value" ]; then
        problem "$var is not set ($what)"
        return
    fi
    case "$value" in
        *"<"* | *">"*)
            problem "$var still holds a placeholder ($what)"
            return
            ;;
    esac
    if ! [[ $value =~ $shape ]]; then
        problem "$var is not in the expected form ($what)"
    fi
}

re_name='^[a-z][a-z0-9-]{1,61}[a-z0-9]$'
re_account='^[a-z][a-z0-9-]{4,28}[a-z0-9]$'
re_id='^[A-Za-z0-9][A-Za-z0-9._:-]*$'
re_bucket='^[a-z0-9][a-z0-9._-]{1,61}[a-z0-9]$'
re_prefix='^[A-Za-z0-9][A-Za-z0-9._/-]*$'
re_usd='^[0-9]+(\.[0-9]+)?$'
re_count='^[1-9][0-9]*$'

wants() {
    case " $steps " in *" $1 "*) return 0 ;; esac
    return 1
}

need CLARITY_GCP_PROJECT "$re_id" "the project to deploy to; source tools/env.sh"
need CLARITY_BRAIN_DEPLOY_REGION "$re_name" "the Cloud Run region"
need CLARITY_BRAIN_DEPLOY_JOB "$re_name" "the Cloud Run job's name"
need CLARITY_BRAIN_DEPLOY_REPOSITORY "$re_name" "the Artifact Registry repository"
need CLARITY_BRAIN_DEPLOY_SERVICE_ACCOUNT "$re_account" "the brain's service account, by name"
need CLARITY_BRAIN_DEPLOY_BUILD_SERVICE_ACCOUNT "$re_account" "the Cloud Build identity, by name"
need CLARITY_BRAIN_DEPLOY_BUCKET_LOCATION "$re_id" "the records bucket's location, used only when this script creates it"
need CLARITY_BRAIN_DEPLOY_TASK_TIMEOUT_SECONDS "$re_count" "the longest one run may take"
need CLARITY_BRAIN_LOCATION "$re_id" "the Vertex AI location of the models"
need CLARITY_BRAIN_DISTILLER_MODEL "$re_id" "the model id that writes families"
need CLARITY_BRAIN_TRIAGE_MODEL "$re_id" "the model id that triages"
need CLARITY_BRAIN_RC_PACK_PARAMETER "$re_id" "the Remote Config parameter holding the pack"
need CLARITY_BRAIN_RC_VERSION_PARAMETER "$re_id" "the Remote Config parameter holding its version"
need CLARITY_BRAIN_MAX_USD_PER_RUN "$re_usd" "the run's cost ceiling in US dollars"
need CLARITY_BRAIN_MAX_OUTPUT_TOKENS "$re_count" "one model call's output cap"
need CLARITY_BRAIN_MAX_SUBMISSIONS_PER_RUN "$re_count" "how many submissions one run takes"
need CLARITY_BRAIN_FIRESTORE_COLLECTION "$re_id" "the Firestore collection the phones' submissions are written to"
need CLARITY_BRAIN_CONSUMED_COLLECTION "$re_id" "the Firestore collection holding one consumed marker per submission id"
need CLARITY_BRAIN_STORAGE_BUCKET "$re_bucket" "the Cloud Storage bucket run records are written to"
# The record prefix is optional (empty by default); when it is set it must be
# a plain object-name prefix, never a placeholder left unfilled.
if [ -n "${CLARITY_BRAIN_RECORD_PREFIX:-}" ]; then
    need CLARITY_BRAIN_RECORD_PREFIX "$re_prefix" "the object-name prefix in front of each run record"
fi
if wants schedule; then
    need CLARITY_BRAIN_DEPLOY_SCHEDULE '^[0-9A-Za-z*/,? -]+$' "the trigger's cron line"
    need CLARITY_BRAIN_DEPLOY_SCHEDULE_TIME_ZONE '^[A-Za-z0-9_/+-]+$' "the cron line's time zone"
    need CLARITY_BRAIN_DEPLOY_SCHEDULER_SERVICE_ACCOUNT "$re_account" "the identity the trigger starts the job as, by name"
fi

if [ -n "$problems" ]; then
    printf 'deploy.sh: the deployment settings are incomplete:\n%s' "$problems" >&2
    printf 'see brain/deploy/env.example and docs/brain.md, Deploying\n' >&2
    exit 2
fi

region=$CLARITY_BRAIN_DEPLOY_REGION
job=$CLARITY_BRAIN_DEPLOY_JOB
repository=$CLARITY_BRAIN_DEPLOY_REPOSITORY
# The records bucket the live run writes to, read straight from the brain's
# own variable: the job is configured with exactly what the code reads, so
# this script can never grant on a bucket the run would not use.
records_bucket=$CLARITY_BRAIN_STORAGE_BUCKET
identity_domain="$project.iam.gserviceaccount.com"
identity="$CLARITY_BRAIN_DEPLOY_SERVICE_ACCOUNT@$identity_domain"
# Cloud Build's dedicated build identity, built from the same configuration.
# It is the full resource name cloudbuild.yaml's serviceAccount field expects;
# it is only ever printed through mask(), so the project id stays hidden.
build_identity="$CLARITY_BRAIN_DEPLOY_BUILD_SERVICE_ACCOUNT@$identity_domain"
build_identity_resource="projects/$project/serviceAccounts/$build_identity"
trigger="$job-schedule"
trigger_identity="${CLARITY_BRAIN_DEPLOY_SCHEDULER_SERVICE_ACCOUNT:-}@$identity_domain"

# --- the checkout -------------------------------------------------------------

command -v git >/dev/null 2>&1 || die "git is needed: the image is built from the committed files of HEAD"
commit=$(git rev-parse --short=12 HEAD 2>/dev/null) || die "this is not a git checkout"
image="$region-docker.pkg.dev/$project/$repository/$job:$commit"

# What the image is built from, as paths in the repository. Every workspace
# member (the root Cargo.toml's `members`) must be here: Cargo loads each
# member's manifest even when building one package with -p, and a member the
# context leaves out stops the build before it compiles anything.
# brain/deploy/check.sh compares this list with Cargo.toml.
context_paths="Cargo.toml Cargo.lock rust-toolchain.toml core ffi lab brain wasm testset"

rust_version=$(git show HEAD:rust-toolchain.toml | sed -n 's/^channel *= *"\([0-9][0-9.]*\)".*/\1/p')
[ -n "$rust_version" ] || die "rust-toolchain.toml at HEAD names no numbered channel"

# One run makes two model calls (triage, then distil), each on the lab's HTTP
# client, whose total timeout, body read included, is HTTP_TIMEOUT in
# lab/src/http.rs. If Cloud Run stops the task before that timeout can fire,
# the process dies mid-call: no record is written and the spend is recorded
# nowhere. So the task timeout must outlive both calls plus a margin for the
# gate and the record. The bound is read from HEAD, the code the image runs.
call_timeout=$(git show HEAD:lab/src/http.rs 2>/dev/null |
    sed -n 's/^pub const HTTP_TIMEOUT: Duration = Duration::from_secs(\([0-9*+ ]*\)).*$/\1/p' |
    tr -d '[:space:]')
case "$call_timeout" in
    "" | *[!0-9*+]*) die "lab/src/http.rs at HEAD does not spell HTTP_TIMEOUT as Duration::from_secs(<numbers, * and + only>)"
        ;;
esac
call_timeout=$((call_timeout))
task_floor=$((2 * call_timeout + 300))
if [ "$CLARITY_BRAIN_DEPLOY_TASK_TIMEOUT_SECONDS" -le "$task_floor" ]; then
    die "CLARITY_BRAIN_DEPLOY_TASK_TIMEOUT_SECONDS=$CLARITY_BRAIN_DEPLOY_TASK_TIMEOUT_SECONDS is not above one run's two model calls plus the gate ($task_floor seconds); raise it"
fi

# The five fixed prompt files the image will carry must be the ones the user
# approved by hash. The brain checks this itself before any distiller call;
# checking here as well means an image that could only refuse is never built.
check_prompts() {
    local table rows=0 path hash actual
    table=$(git show HEAD:dev-diary/ORCHESTRATOR.md |
        sed -n 's/^ *| *`\([^`]*\)` *| *`\([0-9a-f]\{64\}\)` *| *$/\1 \2/p')
    while read -r path hash; do
        [ -n "$path" ] || continue
        rows=$((rows + 1))
        actual=$(git show "HEAD:$path" 2>/dev/null | sha256sum | cut -d' ' -f1)
        if [ "$actual" != "$hash" ]; then
            die "$path at HEAD differs from the sha256 the user approved (dev-diary/ORCHESTRATOR.md); nothing is deployed"
        fi
    done <<EOF
$table
EOF
    [ "$rows" -eq 5 ] || die "dev-diary/ORCHESTRATOR.md at HEAD lists $rows approved prompt files, not five"
}
check_prompts

# shellcheck disable=SC2086
dirty=$(git status --porcelain -- $context_paths 2>/dev/null)

stage=""
cleanup() { [ -z "$stage" ] || rm -rf "$stage"; }
trap cleanup EXIT

# The build context: the committed files of HEAD and nothing else, with the
# Dockerfile where the build expects it.
stage_context() {
    local dir=$1
    # shellcheck disable=SC2086
    git archive --format=tar HEAD -- $context_paths | tar -x -C "$dir" ||
        die "could not stage the build context from HEAD"
}

render_job() {
    local text
    text=$(cat "$script_dir/job.yaml") || die "cannot read job.yaml"
    text=${text//@@JOB@@/$job}
    text=${text//@@RUNTIME_IDENTITY@@/$identity}
    text=${text//@@TASK_TIMEOUT_SECONDS@@/$CLARITY_BRAIN_DEPLOY_TASK_TIMEOUT_SECONDS}
    text=${text//@@IMAGE@@/$image}
    text=${text//@@PROJECT@@/$project}
    text=${text//@@LOCATION@@/$CLARITY_BRAIN_LOCATION}
    text=${text//@@DISTILLER_MODEL@@/$CLARITY_BRAIN_DISTILLER_MODEL}
    text=${text//@@TRIAGE_MODEL@@/$CLARITY_BRAIN_TRIAGE_MODEL}
    text=${text//@@RC_PACK_PARAMETER@@/$CLARITY_BRAIN_RC_PACK_PARAMETER}
    text=${text//@@RC_VERSION_PARAMETER@@/$CLARITY_BRAIN_RC_VERSION_PARAMETER}
    text=${text//@@MAX_USD_PER_RUN@@/$CLARITY_BRAIN_MAX_USD_PER_RUN}
    text=${text//@@MAX_OUTPUT_TOKENS@@/$CLARITY_BRAIN_MAX_OUTPUT_TOKENS}
    text=${text//@@MAX_SUBMISSIONS_PER_RUN@@/$CLARITY_BRAIN_MAX_SUBMISSIONS_PER_RUN}
    text=${text//@@FIRESTORE_COLLECTION@@/$CLARITY_BRAIN_FIRESTORE_COLLECTION}
    text=${text//@@CONSUMED_COLLECTION@@/$CLARITY_BRAIN_CONSUMED_COLLECTION}
    text=${text//@@STORAGE_BUCKET@@/$records_bucket}
    text=${text//@@RECORD_PREFIX@@/${CLARITY_BRAIN_RECORD_PREFIX:-}}
    case "$text" in
        *@@*) die "job.yaml holds a placeholder this script does not fill" ;;
    esac
    printf '%s\n' "$text"
}

# --- steps -------------------------------------------------------------------

step_apis() {
    step "apis: enable what the deployment needs"
    run gcloud services enable \
        run.googleapis.com cloudbuild.googleapis.com artifactregistry.googleapis.com \
        iam.googleapis.com storage.googleapis.com \
        aiplatform.googleapis.com firebaseremoteconfig.googleapis.com \
        --project "$project" || die "could not enable the APIs"
}

step_identity() {
    step "identity: the brain's service account (no key is created)"
    if absent gcloud iam service-accounts describe "$identity" --project "$project"; then
        run gcloud iam service-accounts create "$CLARITY_BRAIN_DEPLOY_SERVICE_ACCOUNT" \
            --display-name "Clarity brain (run identity)" \
            --project "$project" || die "could not create the service account"
    else
        say "    the service account exists"
    fi
    # Each role, and why the run needs it:
    #   aiplatform.user                 call the distiller on Vertex AI
    #   cloudconfig.admin               Firebase Remote Config Admin: read the
    #                                   published pair and write the next one
    #                                   (no narrower predefined role can write)
    #   serviceusage.serviceUsageConsumer
    #                                   the model call names the project as
    #                                   its quota project
    # The records bucket's role is granted on the bucket alone, in `storage`.
    # One role is deliberately not granted here: the live run also reads
    # submissions and writes consumed markers through the Firestore API,
    # which needs roles/datastore.user on the project -- the operator's
    # cutover step (docs/brain.md, Deploying), recorded there, not done by
    # this script.
    local role
    for role in roles/aiplatform.user roles/cloudconfig.admin \
        roles/serviceusage.serviceUsageConsumer; do
        bind gcloud projects add-iam-policy-binding "$project" \
            --member "serviceAccount:$identity" --role "$role" \
            --condition None --quiet || die "could not grant $role"
    done
}

step_storage() {
    step "storage: the records bucket"
    if absent gcloud storage buckets describe "gs://$records_bucket" --project "$project"; then
        run gcloud storage buckets create "gs://$records_bucket" \
            --project "$project" --location "$CLARITY_BRAIN_DEPLOY_BUCKET_LOCATION" \
            --uniform-bucket-level-access --public-access-prevention ||
            die "could not create the bucket"
    else
        say "    the bucket exists"
    fi
    # objectUser on this bucket only: write each run's record. The run reads
    # its submissions from Firestore, so nothing else on the bucket is
    # needed; the bucket may be one an earlier deploy mounted as its state
    # bucket, and the old submissions/ objects in it are simply not read.
    bind gcloud storage buckets add-iam-policy-binding "gs://$records_bucket" \
        --member "serviceAccount:$identity" --role roles/storage.objectUser \
        --project "$project" || die "could not grant the bucket role"
}

step_image() {
    step "image: build $commit and push it"
    [ -z "$dirty" ] || say "    note: the working tree differs from HEAD under the image's paths; the image is built from HEAD ($commit), not from the working tree"
    if absent gcloud artifacts repositories describe "$repository" \
        --location "$region" --project "$project"; then
        run gcloud artifacts repositories create "$repository" \
            --repository-format docker --location "$region" \
            --description "Clarity brain images" \
            --project "$project" || die "could not create the repository"
    else
        say "    the repository exists"
    fi
    local context="<a staged copy of HEAD>"
    if [ "$apply" -eq 1 ]; then
        stage=${stage:-$(mktemp -d)}
        context="$stage/context"
        mkdir "$context" || die "could not stage the build context"
        stage_context "$context"
    else
        say "    (stages: git archive HEAD -- $context_paths)"
    fi
    # The build runs as the dedicated identity from the environment, not as
    # Cloud Build's default service account; cloudbuild.yaml reads this in its
    # serviceAccount field and sends its logs to Cloud Logging.
    run gcloud builds submit "$context" \
        --config "$context/brain/deploy/cloudbuild.yaml" \
        --substitutions "_IMAGE=$image,_RUST_VERSION=$rust_version,_BUILD_IDENTITY=$build_identity_resource" \
        --project "$project" || die "the image build failed"
}

step_job() {
    step "job: the Cloud Run job, from job.yaml"
    local rendered file="<the rendered job.yaml below>"
    rendered=$(render_job) || exit 1
    if [ "$apply" -eq 1 ]; then
        stage=${stage:-$(mktemp -d)}
        file="$stage/job.yaml"
        printf '%s\n' "$rendered" >"$file"
    fi
    run gcloud run jobs replace "$file" --region "$region" --project "$project" ||
        die "could not deploy the job"
    say "    the job definition:"
    printf '%s\n' "$rendered" | grep -v '^ *#' | mask_stream
    say "    Nothing starts it: a job runs only when it is executed (the execute step) or when a resumed trigger fires."
}

step_context() {
    step "context: stage the image's build context"
    if [ "$apply" -eq 1 ]; then
        local dir
        dir=$(mktemp -d) || die "could not make a directory"
        stage_context "$dir"
        say "    $dir"
        say "    build it by hand: docker build -f $dir/brain/deploy/Dockerfile --build-arg RUST_VERSION=$rust_version $dir"
    else
        say "    (stages: git archive HEAD -- $context_paths)"
    fi
}

step_status() {
    step "status: the job and its executions (read-only)"
    run gcloud run jobs describe "$job" --region "$region" --project "$project" \
        --format "yaml(metadata.name,spec.template.spec.template.spec.containers[0].image,spec.template.spec.template.spec.maxRetries,status.executionCount,status.latestCreatedExecution.name,status.latestCreatedExecution.completionTimestamp)" ||
        die "could not describe the job"
    # An explicit format, because gcloud's default table has a RUN BY column
    # naming the operator's account. The status step is read-only, not a
    # reason to put an account on a screen.
    run gcloud run jobs executions list --job "$job" --region "$region" --project "$project" --limit 5 \
        --format "table(metadata.name,status.startTime,status.completionTime,status.conditions[0].type,status.conditions[0].status)" ||
        die "could not list the executions"
}

step_schedule() {
    step "schedule: a Cloud Scheduler trigger, created paused"
    run gcloud services enable cloudscheduler.googleapis.com --project "$project" ||
        die "could not enable Cloud Scheduler"
    if absent gcloud iam service-accounts describe "$trigger_identity" --project "$project"; then
        run gcloud iam service-accounts create "$CLARITY_BRAIN_DEPLOY_SCHEDULER_SERVICE_ACCOUNT" \
            --display-name "Clarity brain (schedule)" \
            --project "$project" || die "could not create the trigger's service account"
    else
        say "    the trigger's service account exists"
    fi
    if absent gcloud scheduler jobs describe "$trigger" --location "$region" --project "$project"; then
        run gcloud scheduler jobs create http "$trigger" \
            --location "$region" \
            --schedule "$CLARITY_BRAIN_DEPLOY_SCHEDULE" \
            --time-zone "$CLARITY_BRAIN_DEPLOY_SCHEDULE_TIME_ZONE" \
            --http-method POST \
            --uri "https://run.googleapis.com/v2/projects/$project/locations/$region/jobs/$job:run" \
            --oauth-service-account-email "$trigger_identity" \
            --project "$project" || die "could not create the trigger"
    else
        say "    the trigger exists"
    fi
    run gcloud scheduler jobs pause "$trigger" --location "$region" --project "$project" ||
        die "could not pause the trigger; pause or delete it by hand now"
    # Granted only after the pause: a trigger that fired in between was
    # refused. run.invoker on this one job, nothing else.
    bind gcloud run jobs add-iam-policy-binding "$job" \
        --region "$region" --project "$project" \
        --member "serviceAccount:$trigger_identity" --role roles/run.invoker ||
        die "could not let the trigger start the job"
    say "    The trigger is paused. Each run it starts may spend up to US\$$CLARITY_BRAIN_MAX_USD_PER_RUN."
    say "    To arm it (a decision): gcloud scheduler jobs resume $trigger --location $region --project $project"
}

step_execute() {
    step "execute: ONE LIVE RUN (ceiling US\$$CLARITY_BRAIN_MAX_USD_PER_RUN, set in the deployed job)"
    say "    It reads the Firestore collection $CLARITY_BRAIN_FIRESTORE_COLLECTION (consumed markers in"
    say "    $CLARITY_BRAIN_CONSUMED_COLLECTION), may call $CLARITY_BRAIN_DISTILLER_MODEL once, and publishes a"
    say "    passing version to the Remote Config parameters $CLARITY_BRAIN_RC_PACK_PARAMETER and $CLARITY_BRAIN_RC_VERSION_PARAMETER."
    run gcloud run jobs execute "$job" --region "$region" --project "$project" --wait
    local rc=$?
    say "    exit $rc; the record is under gs://$records_bucket/${CLARITY_BRAIN_RECORD_PREFIX:-}<run-id> (docs/brain.md, Reading a run record)"
    return "$rc"
}

step_teardown() {
    step "teardown: remove the deployment (the bucket and its records are kept)"
    if [ -n "${CLARITY_BRAIN_DEPLOY_SCHEDULER_SERVICE_ACCOUNT:-}" ]; then
        run gcloud scheduler jobs delete "$trigger" --location "$region" --project "$project" --quiet
        run gcloud iam service-accounts delete "$trigger_identity" --project "$project" --quiet
    else
        say "    No scheduler service account is configured: a trigger from an earlier deploy, if any, is not touched. Pause or delete it by hand."
    fi
    run gcloud run jobs delete "$job" --region "$region" --project "$project" --quiet
    run gcloud artifacts repositories delete "$repository" --location "$region" --project "$project" --quiet
    local role
    for role in roles/aiplatform.user roles/cloudconfig.admin \
        roles/serviceusage.serviceUsageConsumer; do
        run_quiet gcloud projects remove-iam-policy-binding "$project" \
            --member "serviceAccount:$identity" --role "$role" --condition None --quiet
    done
    run_quiet gcloud storage buckets remove-iam-policy-binding "gs://$records_bucket" \
        --member "serviceAccount:$identity" --role roles/storage.objectUser --project "$project"
    run gcloud iam service-accounts delete "$identity" --project "$project" --quiet
    say "    Kept: gs://$records_bucket (run records). Copy what must be committed, then, if it should go:"
    say "      gcloud storage rm --recursive gs://$records_bucket --project $project"
    say "    Kept: the enabled APIs, and Cloud Build's own source bucket."
}

# --- go ----------------------------------------------------------------------

if [ "$apply" -eq 1 ]; then
    command -v gcloud >/dev/null 2>&1 || die "gcloud is needed with --apply"
    say "Deploying the brain to \${CLARITY_GCP_PROJECT}: steps:$(printf ' %s' $steps)"
else
    say "DRY RUN: nothing is called. This is what --apply would run, for steps:$(printf ' %s' $steps)"
fi
say "  job $job in $region, image tag $commit, identity $CLARITY_BRAIN_DEPLOY_SERVICE_ACCOUNT, records bucket $records_bucket"
say "  Cloud Build identity $CLARITY_BRAIN_DEPLOY_BUILD_SERVICE_ACCOUNT (build and push only)"
say "  distiller $CLARITY_BRAIN_DISTILLER_MODEL at $CLARITY_BRAIN_LOCATION, ceiling US\$$CLARITY_BRAIN_MAX_USD_PER_RUN a run"
say "  publishes to the Remote Config parameters $CLARITY_BRAIN_RC_PACK_PARAMETER and $CLARITY_BRAIN_RC_VERSION_PARAMETER"

for s in $steps; do
    "step_$s" || exit $?
done

if [ "$apply" -eq 1 ]; then
    printf '\nDone.\n'
else
    printf '\nDRY RUN complete: nothing was called. Re-run with --apply to do it.\n'
fi
