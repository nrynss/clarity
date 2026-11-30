#!/usr/bin/env bash
# Offline tests for tools/env.sh (issue #12): a second source must switch when
# the selector names another configuration, in the same shell and in a child
# shell that inherited the first source, while the documented default still
# leaves an environment the caller set alone.
#
# Run from anywhere:   bash tools/test_env.sh
#
# Every case builds two throwaway gcloud configuration directories under a fake
# HOME, with invented project ids and empty ADC files. No gcloud call is made,
# no real configuration is read, and no account e-mail exists to print. The
# cases run in their own shell so one cannot leak into the next; the switching
# case runs again under zsh when zsh is installed, because env.sh claims both.

set -uo pipefail

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P) || exit 1
env_sh=$script_dir/env.sh
if [ ! -f "$env_sh" ]; then
    printf 'test_env: missing %s\n' "$env_sh" >&2
    exit 1
fi

tmp=$(mktemp -d "${TMPDIR:-/tmp}/clarity-test-env.XXXXXX") || exit 1
trap 'rm -rf "$tmp"' EXIT

home=$tmp/home
lab=$home/.config/gcloud-clarity
personal=$home/.config/gcloud
custom=$tmp/custom
mkdir -p "$lab/configurations" "$personal/configurations" "$custom/configurations" || exit 1
printf 'lab\n' >"$lab/active_config"
printf '[core]\nproject = invented-lab-project\n' >"$lab/configurations/config_lab.ini"
printf 'personal\n' >"$personal/active_config"
printf '[core]\nproject = invented-personal-project\n' >"$personal/configurations/config_personal.ini"
printf 'custom\n' >"$custom/active_config"
printf '[core]\nproject = invented-custom-project\n' >"$custom/configurations/config_custom.ini"
: >"$lab/application_default_credentials.json"
: >"$personal/application_default_credentials.json"
: >"$custom/application_default_credentials.json"

# A child shell inherits only exported values. It unsets CLOUDSDK_CONFIG and
# asks for personal; the inherited project and ADC path must be recognised as
# the parent's exports and replaced, not kept as if the caller had set them.
child=$tmp/child-switch.sh
cat >"$child" <<'SH'
set -u
env_sh=$1 lab=$2 personal=$3
unset CLOUDSDK_CONFIG
export CLARITY_GCP=personal
. "$env_sh" || { echo "child source failed: $?"; exit 21; }
[ "$CLOUDSDK_CONFIG" = "$personal" ] || { echo "child config: $CLOUDSDK_CONFIG"; exit 22; }
[ "$CLARITY_GCP" = personal ] || { echo "child label: ${CLARITY_GCP-<unset>}"; exit 23; }
[ "$CLARITY_GCP_PROJECT" = invented-personal-project ] ||
    { echo "child project: ${CLARITY_GCP_PROJECT-<unset>}"; exit 24; }
[ "$GOOGLE_APPLICATION_CREDENTIALS" = "$personal/application_default_credentials.json" ] ||
    { echo "child ADC: ${GOOGLE_APPLICATION_CREDENTIALS-<unset>}"; exit 25; }
SH

fails=0
cases=0

# case <name> <shell> <script>: runs the script with env.sh, home, lab,
# personal, custom and the temp root as $1..$6. A non-zero status or any
# output fails the case, so a clean source must also be silent.
case_run() {
    local name=$1 shell=$2 script=$3 out rc
    cases=$((cases + 1))
    out=$("$shell" -f -c "$script" _ "$env_sh" "$home" "$lab" "$personal" "$custom" "$tmp" 2>&1)
    rc=$?
    if [ "$rc" -ne 0 ]; then
        printf 'FAIL %s (status %s)\n%s\n' "$name" "$rc" "$out" >&2
        fails=$((fails + 1))
    elif [ -n "$out" ]; then
        printf 'FAIL %s (unexpected output)\n%s\n' "$name" "$out" >&2
        fails=$((fails + 1))
    else
        printf 'ok   %s\n' "$name"
    fi
}

# One scenario, run under bash and (when present) zsh: the first source selects
# the default lab configuration; asking for personal must actually switch the
# directory, the label, the project and the ADC path; asking for lab must switch
# back. Before the fix the second source kept the lab configuration silently.
switch_script='
set -u
env_sh=$1 home=$2 lab=$3 personal=$4 custom=$5
export HOME=$home
unset CLARITY_GCP CLARITY_GCP_CONFIGURATION CLOUDSDK_CONFIG
unset CLARITY_GCP_PROJECT GOOGLE_APPLICATION_CREDENTIALS
. "$env_sh" || { echo "first source failed: $?"; exit 11; }
[ "$CLOUDSDK_CONFIG" = "$lab" ] || { echo "first config: $CLOUDSDK_CONFIG"; exit 12; }
[ "$CLARITY_GCP" = lab ] || { echo "first label: ${CLARITY_GCP-<unset>}"; exit 13; }
[ "$CLARITY_GCP_PROJECT" = invented-lab-project ] || { echo "first project: ${CLARITY_GCP_PROJECT-<unset>}"; exit 14; }
[ "$GOOGLE_APPLICATION_CREDENTIALS" = "$lab/application_default_credentials.json" ] ||
    { echo "first ADC: ${GOOGLE_APPLICATION_CREDENTIALS-<unset>}"; exit 15; }
export CLARITY_GCP=personal
. "$env_sh" || { echo "second source failed: $?"; exit 21; }
[ "$CLOUDSDK_CONFIG" = "$personal" ] || { echo "switch kept config: $CLOUDSDK_CONFIG"; exit 22; }
[ "$CLARITY_GCP" = personal ] || { echo "switch label: ${CLARITY_GCP-<unset>}"; exit 23; }
[ "$CLARITY_GCP_PROJECT" = invented-personal-project ] ||
    { echo "switch kept project: ${CLARITY_GCP_PROJECT-<unset>}"; exit 24; }
[ "$GOOGLE_APPLICATION_CREDENTIALS" = "$personal/application_default_credentials.json" ] ||
    { echo "switch kept ADC: ${GOOGLE_APPLICATION_CREDENTIALS-<unset>}"; exit 25; }
export CLARITY_GCP=lab
. "$env_sh" || { echo "third source failed: $?"; exit 31; }
[ "$CLOUDSDK_CONFIG" = "$lab" ] || { echo "switch back config: $CLOUDSDK_CONFIG"; exit 32; }
[ "$CLARITY_GCP_PROJECT" = invented-lab-project ] ||
    { echo "switch back project: ${CLARITY_GCP_PROJECT-<unset>}"; exit 33; }
[ "$GOOGLE_APPLICATION_CREDENTIALS" = "$lab/application_default_credentials.json" ] ||
    { echo "switch back ADC: ${GOOGLE_APPLICATION_CREDENTIALS-<unset>}"; exit 34; }
'
case_run "switching (bash)" bash "$switch_script"
if command -v zsh >/dev/null 2>&1; then
    case_run "switching (zsh)" zsh "$switch_script"
else
    printf 'skip switching (zsh): no zsh\n'
fi

# The review's Medium: the switch must also work in a child shell. The child
# inherits the exported CLOUDSDK_CONFIG, label, project and ADC path, but not
# the parent's shell variables; before the records were exported it treated the
# inherited project and ADC as caller-set and kept the lab values while the
# label said personal.
case_run "a child shell switches too" bash '
set -u
env_sh=$1 home=$2 lab=$3 personal=$4 custom=$5 tmp=$6
export HOME=$home
unset CLARITY_GCP CLARITY_GCP_CONFIGURATION CLOUDSDK_CONFIG
unset CLARITY_GCP_PROJECT GOOGLE_APPLICATION_CREDENTIALS
. "$env_sh" || { echo "parent source failed: $?"; exit 11; }
bash "$tmp/child-switch.sh" "$env_sh" "$lab" "$personal" ||
    { echo "child switch failed: $?"; exit 12; }
'

# The default (no selector) still leaves an environment the caller set alone:
# a custom CLOUDSDK_CONFIG, project and ADC path are kept, the label is unset
# because the directory is neither known one, and nothing is printed.
case_run "caller-set environment is kept" bash '
set -u
env_sh=$1 home=$2 lab=$3 personal=$4 custom=$5
export HOME=$home
unset CLARITY_GCP CLARITY_GCP_CONFIGURATION
export CLOUDSDK_CONFIG=$custom
export CLARITY_GCP_PROJECT=invented-caller-project
export GOOGLE_APPLICATION_CREDENTIALS=$custom/caller.json
: >"$GOOGLE_APPLICATION_CREDENTIALS"
. "$env_sh" || { echo "source failed: $?"; exit 11; }
[ "$CLOUDSDK_CONFIG" = "$custom" ] || { echo "config: $CLOUDSDK_CONFIG"; exit 12; }
[ "$CLARITY_GCP_PROJECT" = invented-caller-project ] || { echo "project: $CLARITY_GCP_PROJECT"; exit 13; }
[ "$GOOGLE_APPLICATION_CREDENTIALS" = "$custom/caller.json" ] || { echo "ADC: $GOOGLE_APPLICATION_CREDENTIALS"; exit 14; }
[ -z "${CLARITY_GCP:-}" ] || { echo "label: ${CLARITY_GCP-<unset>}"; exit 15; }
'

# A caller-set CLOUDSDK_CONFIG that agrees with an explicit selector still
# switches the values this file exported for the previous configuration.
case_run "external switch replaces this file's own values" bash '
set -u
env_sh=$1 home=$2 lab=$3 personal=$4 custom=$5
export HOME=$home
unset CLARITY_GCP CLARITY_GCP_CONFIGURATION CLOUDSDK_CONFIG
unset CLARITY_GCP_PROJECT GOOGLE_APPLICATION_CREDENTIALS
. "$env_sh" || { echo "first source failed: $?"; exit 11; }
export CLOUDSDK_CONFIG=$personal
export CLARITY_GCP=personal
. "$env_sh" || { echo "second source failed: $?"; exit 21; }
[ "$CLOUDSDK_CONFIG" = "$personal" ] || { echo "config: $CLOUDSDK_CONFIG"; exit 22; }
[ "$CLARITY_GCP_PROJECT" = invented-personal-project ] ||
    { echo "project: ${CLARITY_GCP_PROJECT-<unset>}"; exit 23; }
[ "$GOOGLE_APPLICATION_CREDENTIALS" = "$personal/application_default_credentials.json" ] ||
    { echo "ADC: ${GOOGLE_APPLICATION_CREDENTIALS-<unset>}"; exit 24; }
'

# An explicit selector that disagrees with a caller-set CLOUDSDK_CONFIG is
# reported and changes nothing, instead of spending on the other account in
# silence. The message names both sides and how to fix it.
case_run "conflict is reported and leaves the credentials alone" bash '
set -u
env_sh=$1 home=$2 lab=$3 personal=$4 custom=$5 tmp=$6
export HOME=$home
unset CLARITY_GCP CLARITY_GCP_CONFIGURATION
export CLOUDSDK_CONFIG=$lab
export CLARITY_GCP_PROJECT=invented-caller-project
export GOOGLE_APPLICATION_CREDENTIALS=$lab/caller.json
: >"$GOOGLE_APPLICATION_CREDENTIALS"
export CLARITY_GCP=personal
err=$tmp/err
. "$env_sh" 2>"$err"
rc=$?
[ "$rc" -ne 0 ] || { echo "the conflict was not reported"; exit 11; }
[ "$CLOUDSDK_CONFIG" = "$lab" ] || { echo "config changed: $CLOUDSDK_CONFIG"; exit 12; }
[ "$CLARITY_GCP_PROJECT" = invented-caller-project ] || { echo "project changed: $CLARITY_GCP_PROJECT"; exit 13; }
[ "$GOOGLE_APPLICATION_CREDENTIALS" = "$lab/caller.json" ] || { echo "ADC changed: $GOOGLE_APPLICATION_CREDENTIALS"; exit 14; }
grep -q "personal" "$err" || { echo "message does not name the selector"; exit 15; }
grep -q "lab" "$err" || { echo "message does not name the directory in use"; exit 16; }
grep -q "CLOUDSDK_CONFIG" "$err" || { echo "message does not say how to fix it"; exit 17; }
[ "$CLARITY_GCP" = lab ] ||
    { echo "label does not describe the config in use: ${CLARITY_GCP-<unset>}"; exit 18; }
'

# A custom directory named only through CLOUDSDK_CONFIG is legitimate and
# unnamed; a first source with no selector leaves the caller label unset.
case_run "a custom directory stays unnamed" bash '
set -u
env_sh=$1 home=$2 lab=$3 personal=$4 custom=$5
export HOME=$home
unset CLARITY_GCP CLARITY_GCP_CONFIGURATION CLARITY_GCP_PROJECT GOOGLE_APPLICATION_CREDENTIALS
export CLOUDSDK_CONFIG=$custom
. "$env_sh" || { echo "source failed: $?"; exit 11; }
[ "$CLOUDSDK_CONFIG" = "$custom" ] || { echo "config: $CLOUDSDK_CONFIG"; exit 12; }
[ "$CLARITY_GCP_PROJECT" = invented-custom-project ] ||
    { echo "project: ${CLARITY_GCP_PROJECT-<unset>}"; exit 13; }
[ -z "${CLARITY_GCP:-}" ] || { echo "label: ${CLARITY_GCP-<unset>}"; exit 14; }
'

# A named configuration inside the selected directory still supplies the
# project, even though another configuration is active.
case_run "a named configuration selects its project" bash '
set -u
env_sh=$1 home=$2 lab=$3 personal=$4 custom=$5 tmp=$6
printf "[core]\nproject = invented-named-project\n" >"$lab/configurations/config_clarity.ini"
export HOME=$home
unset CLARITY_GCP CLARITY_GCP_CONFIGURATION CLOUDSDK_CONFIG
unset CLARITY_GCP_PROJECT GOOGLE_APPLICATION_CREDENTIALS
export CLARITY_GCP_CONFIGURATION=clarity
. "$env_sh" || { echo "source failed: $?"; exit 11; }
[ "$CLOUDSDK_CONFIG" = "$lab" ] || { echo "config: $CLOUDSDK_CONFIG"; exit 12; }
[ "$CLARITY_GCP_PROJECT" = invented-named-project ] ||
    { echo "project: ${CLARITY_GCP_PROJECT-<unset>}"; exit 13; }
[ "$CLARITY_GCP" = lab ] || { echo "label: ${CLARITY_GCP-<unset>}"; exit 14; }
'

# A switch to a configuration that names no project fails and leaves the
# previous configuration intact, rather than half-switching to the new
# directory while the project and ADC path still belong to the old one.
case_run "a project-less switch fails without a half-switch" bash '
set -u
env_sh=$1 home=$2 lab=$3 personal=$4 custom=$5 tmp=$6
home2=$tmp/home-noproject
mkdir -p "$home2/.config/gcloud-clarity/configurations" "$home2/.config/gcloud/configurations"
printf "lab\n" >"$home2/.config/gcloud-clarity/active_config"
printf "[core]\nproject = invented-lab-project\n" >"$home2/.config/gcloud-clarity/configurations/config_lab.ini"
printf "personal\n" >"$home2/.config/gcloud/active_config"
printf "[core]\nregion = invented-region\n" >"$home2/.config/gcloud/configurations/config_personal.ini"
: >"$home2/.config/gcloud-clarity/application_default_credentials.json"
: >"$home2/.config/gcloud/application_default_credentials.json"
export HOME=$home2
unset CLARITY_GCP CLARITY_GCP_CONFIGURATION CLOUDSDK_CONFIG
unset CLARITY_GCP_PROJECT GOOGLE_APPLICATION_CREDENTIALS
. "$env_sh" || { echo "first source failed: $?"; exit 11; }
export CLARITY_GCP=personal
err=$tmp/err-noproject
. "$env_sh" 2>"$err"
rc=$?
[ "$rc" -ne 0 ] || { echo "the missing project was not reported"; exit 12; }
[ "$CLOUDSDK_CONFIG" = "$home2/.config/gcloud-clarity" ] ||
    { echo "config half-switched: $CLOUDSDK_CONFIG"; exit 13; }
[ "$CLARITY_GCP" = lab ] || { echo "label half-switched: ${CLARITY_GCP-<unset>}"; exit 14; }
[ "$CLARITY_GCP_PROJECT" = invented-lab-project ] ||
    { echo "project half-switched: ${CLARITY_GCP_PROJECT-<unset>}"; exit 15; }
[ "$GOOGLE_APPLICATION_CREDENTIALS" = "$home2/.config/gcloud-clarity/application_default_credentials.json" ] ||
    { echo "ADC half-switched: ${GOOGLE_APPLICATION_CREDENTIALS-<unset>}"; exit 16; }
grep -q "CLARITY_GCP_PROJECT" "$err" || { echo "message does not name the project"; exit 17; }
'

if [ "$fails" -ne 0 ]; then
    printf '\n%d of %d env.sh cases failed\n' "$fails" "$cases" >&2
    exit 1
fi
printf '\nall %d env.sh cases passed\n' "$cases"
