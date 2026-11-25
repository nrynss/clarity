# tools/env.sh -- source this, never run it, before any live run.
#
#   source tools/env.sh                  # lab configuration (default)
#   CLARITY_GCP=personal source tools/env.sh
#   CLARITY_GCP=personal CLARITY_GCP_CONFIGURATION=<name> source tools/env.sh
#
# It selects one gcloud configuration directory and exports what the lab and
# any live tool need:
#
#   CLARITY_GCP                    lab | personal, for the configuration directory
#                                  actually selected (absent for a custom directory)
#   CLOUDSDK_CONFIG                the selected configuration directory
#   GOOGLE_APPLICATION_CREDENTIALS $CLOUDSDK_CONFIG/application_default_credentials.json
#   CLARITY_GCP_PROJECT            [core] project of that configuration's active config,
#                                  or of the one named by CLARITY_GCP_CONFIGURATION
#
# CLARITY_GCP_CONFIGURATION (optional) names a gcloud configuration inside the
# selected directory. When set, the project is read from that configuration's
# [core] project instead of the active one's, so the project does not depend on
# which configuration happens to be active. Unset, nothing changes. A name
# with no such configuration fails, names it on stderr and exports nothing.
# One-time setup (no id is kept in this repository; <name> and <id> are yours):
#
#   CLOUDSDK_CONFIG=<the directory selected above> \
#       gcloud config configurations create <name> --no-activate
#   CLOUDSDK_CONFIG=<the directory selected above> \
#       gcloud config set project <id> --configuration <name>
#
# Then:  CLARITY_GCP=personal CLARITY_GCP_CONFIGURATION=<name> source tools/env.sh
#
# Rules it keeps:
#   - A variable that is already set is left alone.
#   - A missing configuration is named on stderr; the caller's shell survives.
#   - It holds no credential value of its own and prints no secret.
#   - Nothing here shells out to gcloud, and no project id is hard-coded.
#   - The account e-mail is never read, exported or printed.
#
# It works from bash and zsh, from any directory, in any worktree: the caller's
# cwd is not used and no path is assumed.

# --- sourced, not executed ---------------------------------------------------

_clarity_sourced=0
if [ -n "${BASH_SOURCE:-}" ]; then
    # bash: the sourced file is BASH_SOURCE[0], which is not $0 unless executed.
    [ "${BASH_SOURCE[0]}" != "$0" ] && _clarity_sourced=1
elif [ -n "${ZSH_VERSION:-}" ]; then
    # zsh: a sourced file adds ':file' to ZSH_EVAL_CONTEXT; top-level does not.
    case "${ZSH_EVAL_CONTEXT:-}" in
        *:file) _clarity_sourced=1 ;;
    esac
elif [ "${0##*/}" != "env.sh" ]; then
    # Neither bash nor zsh, but this file is not the shell's own argv[0].
    _clarity_sourced=1
fi

if [ "$_clarity_sourced" -ne 1 ]; then
    printf 'tools/env.sh: source this file, do not execute it:\n    source tools/env.sh\n' >&2
    exit 1
fi
unset _clarity_sourced

# --- configuration selection -------------------------------------------------

_clarity_gcp=${CLARITY_GCP:-lab}
_clarity_home=${HOME:-}
if [ -z "$_clarity_home" ]; then
    printf 'tools/env.sh: HOME is not set; cannot locate a gcloud configuration\n' >&2
    unset _clarity_gcp _clarity_home
    return 1
fi
case "$_clarity_gcp" in
    lab) _clarity_default_config=$_clarity_home/.config/gcloud-clarity ;;
    personal) _clarity_default_config=$_clarity_home/.config/gcloud ;;
    *)
        printf "tools/env.sh: CLARITY_GCP must be 'lab' or 'personal' (got '%s'); nothing exported\n" \
            "$_clarity_gcp" >&2
        unset _clarity_gcp _clarity_home _clarity_default_config
        return 1
        ;;
esac

# An already-set CLOUDSDK_CONFIG wins; the project, the ADC file and the label
# then come from that configuration, so the selection stays coherent.
if [ -n "${CLOUDSDK_CONFIG:-}" ]; then
    _clarity_config=$CLOUDSDK_CONFIG
else
    _clarity_config=$_clarity_default_config
fi
unset _clarity_gcp _clarity_default_config

if [ ! -d "$_clarity_config" ]; then
    printf 'tools/env.sh: CLOUDSDK_CONFIG is missing: %s is not a directory\n' \
        "$_clarity_config" >&2
    unset _clarity_config _clarity_home
    return 1
fi

# A named configuration must exist before anything is exported. gcloud names
# are lower-case letters, digits and hyphens, so a name with a path separator
# or a dot can never be one.
if [ -n "${CLARITY_GCP_CONFIGURATION:-}" ]; then
    _clarity_named_ini=
    case "$CLARITY_GCP_CONFIGURATION" in
        *[!a-z0-9-]* | -*) ;;
        *)
            _clarity_named_ini=$_clarity_config/configurations/config_$CLARITY_GCP_CONFIGURATION.ini
            [ -f "$_clarity_named_ini" ] ||
                _clarity_named_ini=$_clarity_config/configurations/config_$CLARITY_GCP_CONFIGURATION
            [ -f "$_clarity_named_ini" ] || _clarity_named_ini=
            ;;
    esac
    if [ -z "$_clarity_named_ini" ]; then
        printf "tools/env.sh: CLARITY_GCP_CONFIGURATION names no gcloud configuration: '%s' under %s; nothing exported\n" \
            "$CLARITY_GCP_CONFIGURATION" "$_clarity_config" >&2
        unset _clarity_named_ini _clarity_config _clarity_home
        return 1
    fi
fi
export CLOUDSDK_CONFIG=$_clarity_config

# CLARITY_GCP describes the configuration in use, never the selector that was
# asked for: with CLOUDSDK_CONFIG already pointing at the personal directory,
# the label must say personal even though the selector defaulted to lab. A
# directory that is neither known one is legitimate and unnamed: leave the
# caller's CLARITY_GCP exactly as it was, unset included.
_clarity_label=
case "${_clarity_config%/}" in
    "$_clarity_home/.config/gcloud-clarity") _clarity_label=lab ;;
    "$_clarity_home/.config/gcloud") _clarity_label=personal ;;
esac
if [ -n "$_clarity_label" ]; then
    export CLARITY_GCP=$_clarity_label
fi
unset _clarity_label _clarity_home

# --- project id from the active configuration --------------------------------

# gcloud records the active configuration's name in active_config and its
# settings in configurations/config_<name>. Newer layouts keep the '.ini'
# suffix; older ones do not. Read it as text: no gcloud call, no hard-coded id.
_clarity_read_project() {
    awk '
        /^[[:space:]]*\[/ {
            section = $0
            gsub(/[][[:space:]]/, "", section)
            next
        }
        section == "core" && /^[[:space:]]*project[[:space:]]*=/ {
            sub(/^[^=]*=[[:space:]]*/, "")
            sub(/[[:space:]]+$/, "")
            sub(/\r$/, "")
            print
            exit
        }
    ' "$1"
}
_clarity_project=
_clarity_active_file=$_clarity_config/active_config
if [ -n "${_clarity_named_ini:-}" ]; then
    # Named configuration: its file was found above; the active one is not read.
    _clarity_ini=$_clarity_named_ini
    _clarity_project=$(_clarity_read_project "$_clarity_ini")
elif [ -f "$_clarity_active_file" ]; then
    _clarity_active=
    IFS= read -r _clarity_active <"$_clarity_active_file" || true
    if [ -n "$_clarity_active" ]; then
        _clarity_ini=$_clarity_config/configurations/config_$_clarity_active.ini
        [ -f "$_clarity_ini" ] || _clarity_ini=$_clarity_config/configurations/config_$_clarity_active
        if [ -f "$_clarity_ini" ]; then
            _clarity_project=$(_clarity_read_project "$_clarity_ini")
        else
            printf 'tools/env.sh: configuration file is missing: %s\n' \
                "$_clarity_ini" >&2
        fi
    else
        printf 'tools/env.sh: no active configuration recorded in %s\n' \
            "$_clarity_active_file" >&2
    fi
else
    printf 'tools/env.sh: active configuration is missing: %s\n' \
        "$_clarity_active_file" >&2
fi
unset _clarity_active_file _clarity_active _clarity_ini _clarity_named_ini
unset -f _clarity_read_project

if [ -z "${CLARITY_GCP_PROJECT:-}" ]; then
    if [ -n "$_clarity_project" ]; then
        export CLARITY_GCP_PROJECT=$_clarity_project
    else
        if [ -n "${CLARITY_GCP_CONFIGURATION:-}" ]; then
            printf "tools/env.sh: CLARITY_GCP_PROJECT is not set: no [core] project in the configuration '%s' under %s; set it yourself or fix that configuration\n" \
                "$CLARITY_GCP_CONFIGURATION" "$_clarity_config" >&2
        else
            printf 'tools/env.sh: CLARITY_GCP_PROJECT is not set: no [core] project in the active configuration under %s; set it yourself or fix that configuration\n' \
                "$_clarity_config" >&2
        fi
        unset _clarity_project _clarity_config
        return 1
    fi
fi
unset _clarity_project

# --- Application Default Credentials -----------------------------------------

if [ -z "${GOOGLE_APPLICATION_CREDENTIALS:-}" ]; then
    export GOOGLE_APPLICATION_CREDENTIALS=$_clarity_config/application_default_credentials.json
    if [ ! -f "$GOOGLE_APPLICATION_CREDENTIALS" ]; then
        # The path is the correct one for this configuration; the file is
        # created by 'gcloud auth application-default login'. Say so, do not
        # fail: other exports are still valid and the refresh may come later.
        printf 'tools/env.sh: GOOGLE_APPLICATION_CREDENTIALS is set but the ADC file is missing: %s (run: gcloud auth application-default login)\n' \
            "$GOOGLE_APPLICATION_CREDENTIALS" >&2
    fi
fi
unset _clarity_config

# --- keyring values ----------------------------------------------------------
#
# Secrets other than ADC live in the keyring entries written by 'secret-tool
# store' as 'service <x> account clarity'. Add an entry here when a task needs
# one; the value is exported under the variable name given, and an already-set
# variable is left alone. Entries so far: the Featherless key (T0.6). T5.1 adds
# the App Check debug token and T8.2 the Android keystore:
#
#   _clarity_keyring_export CLARITY_APPCHECK_DEBUG_TOKEN firebase-appcheck-debug
#   _clarity_keyring_export CLARITY_ANDROID_KEYSTORE android-keystore

_clarity_keyring_export() {
    _clarity_kr_var=$1
    _clarity_kr_service=$2
    eval "_clarity_kr_current=\${$_clarity_kr_var-}"
    if [ -z "$_clarity_kr_current" ] && command -v secret-tool >/dev/null 2>&1; then
        _clarity_kr_value=$(secret-tool lookup service "$_clarity_kr_service" account clarity 2>/dev/null) || _clarity_kr_value=
        if [ -n "$_clarity_kr_value" ]; then
            export "$_clarity_kr_var=$_clarity_kr_value"
        fi
        unset _clarity_kr_value
    fi
    unset _clarity_kr_var _clarity_kr_service _clarity_kr_current
}

# An absent entry is not an error: the variable stays unset.
_clarity_keyring_export FEATHERLESS_API_KEY featherless

unset -f _clarity_keyring_export
