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
# which configuration happens to be active. Unset, nothing changes. A name with
# no such configuration fails and names it on stderr.
#
# A directory that is neither of the two known ones is legitimate when it is
# named only by CLOUDSDK_CONFIG: it is used, it is unnamed, and the caller's
# CLARITY_GCP is left exactly as it was, unset included. Asking for lab or
# personal *and* naming another directory at the same time is a conflict, not a
# selection: it fails and names both, because the run would otherwise use the
# other account.
#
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
#   - A variable the caller set is left alone. A value this file exported is its
#     own, in this shell and in a child shell that inherited it: a later source
#     with another selector replaces it, so CLARITY_GCP=personal source
#     tools/env.sh really switches instead of silently keeping the default. The
#     records that make this possible are exported too, so the guarantee does
#     not stop at the shell that sourced the file. A value the caller re-set to
#     the same text as this file's export is indistinguishable and is replaced
#     by the equivalent value for the selected configuration.
#   - An explicit selector that disagrees with a CLOUDSDK_CONFIG the caller set
#     is an error named on stderr. CLOUDSDK_CONFIG, CLARITY_GCP_PROJECT and
#     GOOGLE_APPLICATION_CREDENTIALS are left untouched; only CLARITY_GCP is set
#     to describe the directory still in use (or unset when it was this file's
#     and that directory is unnamed), so the label never disagrees with the
#     credentials. The caller's shell survives.
#   - After a source, CLARITY_GCP holds the label of the configuration in use
#     and is the selector on the next source: pass the other label to switch
#     back, because a bare source keeps the configuration already in use.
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

# --- values this file exported on an earlier source --------------------------

# CLARITY_GCP is both the selector and the label of the directory in use, so a
# second source cannot tell its own earlier export from a value the caller set.
# The four variables below record what this file exported last time. They are
# exported too, so a child shell that inherits this file's CLOUDSDK_CONFIG,
# CLARITY_GCP, CLARITY_GCP_PROJECT and GOOGLE_APPLICATION_CREDENTIALS can still
# tell them from values the caller set and switch instead of keeping the
# parent's project and ADC path. A current value that still equals its record is
# ours to replace; any other value was set by the caller and is left alone. This
# is what makes CLARITY_GCP=personal source tools/env.sh switch, in this shell
# and in a child of one that already sourced the default.
_clarity_exported_value() {
    case "$1" in
        CLOUDSDK_CONFIG) printf '%s' "${_CLARITY_ENV_EXPORTED_CLOUDSDK_CONFIG:-}" ;;
        CLARITY_GCP) printf '%s' "${_CLARITY_ENV_EXPORTED_LABEL:-}" ;;
        CLARITY_GCP_PROJECT) printf '%s' "${_CLARITY_ENV_EXPORTED_PROJECT:-}" ;;
        GOOGLE_APPLICATION_CREDENTIALS) printf '%s' "${_CLARITY_ENV_EXPORTED_ADC:-}" ;;
    esac
}

# True when $1 holds a value this file exported, here or in a parent shell. A
# value the caller set, including one the caller re-set to the same text, cannot
# be told apart from ours; replacing it with the equivalent value for the
# selected configuration is the documented behaviour of a switch.
_clarity_is_own() {
    _clarity_own_prev=$(_clarity_exported_value "$1")
    eval "_clarity_own_cur=\${$1-}"
    if [ -n "$_clarity_own_prev" ] && [ "$_clarity_own_cur" = "$_clarity_own_prev" ]; then
        unset _clarity_own_prev _clarity_own_cur
        return 0
    fi
    unset _clarity_own_prev _clarity_own_cur
    return 1
}

# --- configuration selection -------------------------------------------------

_clarity_gcp=${CLARITY_GCP:-lab}
_clarity_home=${HOME:-}
if [ -z "$_clarity_home" ]; then
    printf 'tools/env.sh: HOME is not set; cannot locate a gcloud configuration\n' >&2
    unset _clarity_gcp _clarity_home
    unset -f _clarity_exported_value _clarity_is_own
    return 1
fi
case "$_clarity_gcp" in
    lab) _clarity_default_config=$_clarity_home/.config/gcloud-clarity ;;
    personal) _clarity_default_config=$_clarity_home/.config/gcloud ;;
    *)
        printf "tools/env.sh: CLARITY_GCP must be 'lab' or 'personal' (got '%s'); nothing exported\n" \
            "$_clarity_gcp" >&2
        unset _clarity_gcp _clarity_home _clarity_default_config
        unset -f _clarity_exported_value _clarity_is_own
        return 1
        ;;
esac

# A CLOUDSDK_CONFIG the caller set wins. One this file exported on an earlier
# source is replaced by the default for the selector now asked for, so a second
# source with another selector actually switches. The project, the ADC file and
# the label then come from whichever directory is chosen, so the selection
# stays coherent.
_clarity_config_ours=0
if [ -n "${CLOUDSDK_CONFIG:-}" ] && ! _clarity_is_own CLOUDSDK_CONFIG; then
    _clarity_config=$CLOUDSDK_CONFIG
else
    _clarity_config=$_clarity_default_config
    _clarity_config_ours=1
fi
unset _clarity_default_config

# A failed source leaves the previous configuration in use, so the label must
# keep describing that directory rather than the selector that was refused.
# This is the same rule as on success, applied to the directory still exported.
_clarity_repair_label() {
    case "${CLOUDSDK_CONFIG:-}" in
        "$_clarity_home/.config/gcloud-clarity") _clarity_repair=lab ;;
        "$_clarity_home/.config/gcloud") _clarity_repair=personal ;;
        *) _clarity_repair= ;;
    esac
    if [ -n "$_clarity_repair" ]; then
        export CLARITY_GCP=$_clarity_repair
        export _CLARITY_ENV_EXPORTED_LABEL=$_clarity_repair
    elif _clarity_is_own CLARITY_GCP; then
        unset CLARITY_GCP
        export _CLARITY_ENV_EXPORTED_LABEL=
    fi
    unset _clarity_repair
}

if [ ! -d "$_clarity_config" ]; then
    printf 'tools/env.sh: CLOUDSDK_CONFIG is missing: %s is not a directory\n' \
        "$_clarity_config" >&2
    _clarity_repair_label
    unset _clarity_config _clarity_config_ours _clarity_home _clarity_gcp
    unset -f _clarity_exported_value _clarity_is_own _clarity_repair_label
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
        printf "tools/env.sh: CLARITY_GCP_CONFIGURATION names no gcloud configuration: '%s' under %s; CLOUDSDK_CONFIG, CLARITY_GCP_PROJECT and GOOGLE_APPLICATION_CREDENTIALS are unchanged, and CLARITY_GCP describes the directory still in use, if any\n" \
            "$CLARITY_GCP_CONFIGURATION" "$_clarity_config" >&2
        _clarity_repair_label
        unset _clarity_named_ini _clarity_config _clarity_config_ours _clarity_home _clarity_gcp
        unset -f _clarity_exported_value _clarity_is_own _clarity_repair_label
        return 1
    fi
fi

# CLARITY_GCP describes the configuration in use, never the selector that was
# asked for: with CLOUDSDK_CONFIG already pointing at the personal directory,
# the label must say personal even though the selector defaulted to lab. A
# directory that is neither known one is legitimate and unnamed when only
# CLOUDSDK_CONFIG names it; the caller's CLARITY_GCP is then left exactly as it
# was, unset included. (An explicit selector with such a directory is the
# conflict handled below.)
_clarity_label=
case "${_clarity_config%/}" in
    "$_clarity_home/.config/gcloud-clarity") _clarity_label=lab ;;
    "$_clarity_home/.config/gcloud") _clarity_label=personal ;;
esac

# An explicit selector is one the caller set, not a label this file exported on
# an earlier source. If it disagrees with a directory the caller pinned through
# CLOUDSDK_CONFIG, the run would use the other account: say so, leave the
# directory, project and ADC path untouched, repair only the label and fail. A
# selector this file exported never reaches this check, because the directory it
# named was replaced by the new selector's default above.
_clarity_explicit=0
if [ -n "${CLARITY_GCP+x}" ] && ! _clarity_is_own CLARITY_GCP; then
    _clarity_explicit=1
fi
if [ "$_clarity_config_ours" -eq 0 ] && [ "$_clarity_explicit" -eq 1 ] &&
    [ "${_clarity_label:-}" != "$_clarity_gcp" ]; then
    if [ -n "$_clarity_label" ]; then
        printf "tools/env.sh: asked for '%s' but CLOUDSDK_CONFIG already selects '%s'; unset CLOUDSDK_CONFIG, CLARITY_GCP_PROJECT and GOOGLE_APPLICATION_CREDENTIALS first, or drop the selector; those three are unchanged and CLARITY_GCP names the directory in use\n" \
            "$_clarity_gcp" "$_clarity_label" >&2
    else
        printf "tools/env.sh: asked for '%s' but CLOUDSDK_CONFIG names neither the lab nor the personal directory; unset CLOUDSDK_CONFIG, CLARITY_GCP_PROJECT and GOOGLE_APPLICATION_CREDENTIALS first, or drop the selector; those three are unchanged and CLARITY_GCP is left as it was\n" \
            "$_clarity_gcp" >&2
    fi
    _clarity_repair_label
    unset _clarity_explicit _clarity_config _clarity_config_ours _clarity_gcp
    unset _clarity_home _clarity_label _clarity_named_ini
    unset -f _clarity_exported_value _clarity_is_own _clarity_repair_label
    return 1
fi
unset _clarity_explicit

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

# A project the caller set is left alone, even when the configuration names
# none. A project this file exported earlier belongs to the old directory and
# is replaced; when the new directory names no project, nothing is exported and
# the source fails, rather than carrying the old project into the new account.
_clarity_project_ours=1
if [ -n "${CLARITY_GCP_PROJECT:-}" ] && ! _clarity_is_own CLARITY_GCP_PROJECT; then
    _clarity_project_ours=0
fi
if [ "$_clarity_project_ours" -eq 1 ] && [ -z "$_clarity_project" ]; then
    if [ -n "${CLARITY_GCP_CONFIGURATION:-}" ]; then
        printf "tools/env.sh: CLARITY_GCP_PROJECT is not set: no [core] project in the configuration '%s' under %s; set it yourself or fix that configuration\n" \
            "$CLARITY_GCP_CONFIGURATION" "$_clarity_config" >&2
    else
        printf 'tools/env.sh: CLARITY_GCP_PROJECT is not set: no [core] project in the active configuration under %s; set it yourself or fix that configuration\n' \
            "$_clarity_config" >&2
    fi
    _clarity_repair_label
    unset _clarity_project _clarity_project_ours _clarity_config _clarity_config_ours
    unset _clarity_home _clarity_label _clarity_gcp
    unset -f _clarity_exported_value _clarity_is_own _clarity_repair_label
    return 1
fi

# --- Application Default Credentials -----------------------------------------

# A path the caller set is left alone. The default path belongs to the selected
# directory, so a value this file exported for the old one is replaced.
_clarity_adc_ours=1
if [ -n "${GOOGLE_APPLICATION_CREDENTIALS:-}" ] && ! _clarity_is_own GOOGLE_APPLICATION_CREDENTIALS; then
    _clarity_adc_ours=0
fi
_clarity_adc=$_clarity_config/application_default_credentials.json

# --- exports -----------------------------------------------------------------

# Nothing is exported before this point, so a failure above leaves the shell in
# the configuration it already had instead of a half-switched one. The records
# are exported with the values they describe, so a child shell inherits both
# and can still tell this file's exports from values the caller set.
export CLOUDSDK_CONFIG=$_clarity_config
if [ "$_clarity_config_ours" -eq 1 ]; then
    export _CLARITY_ENV_EXPORTED_CLOUDSDK_CONFIG=$_clarity_config
else
    export _CLARITY_ENV_EXPORTED_CLOUDSDK_CONFIG=
fi

if [ -n "$_clarity_label" ]; then
    export CLARITY_GCP=$_clarity_label
    export _CLARITY_ENV_EXPORTED_LABEL=$_clarity_label
else
    if _clarity_is_own CLARITY_GCP; then
        unset CLARITY_GCP
    fi
    export _CLARITY_ENV_EXPORTED_LABEL=
fi

if [ "$_clarity_project_ours" -eq 1 ]; then
    export CLARITY_GCP_PROJECT=$_clarity_project
    export _CLARITY_ENV_EXPORTED_PROJECT=$_clarity_project
else
    export _CLARITY_ENV_EXPORTED_PROJECT=
fi

if [ "$_clarity_adc_ours" -eq 1 ]; then
    export GOOGLE_APPLICATION_CREDENTIALS=$_clarity_adc
    export _CLARITY_ENV_EXPORTED_ADC=$_clarity_adc
    if [ ! -f "$GOOGLE_APPLICATION_CREDENTIALS" ]; then
        # The path is the correct one for this configuration; the file is
        # created by 'gcloud auth application-default login'. Say so, do not
        # fail: other exports are still valid and the refresh may come later.
        printf 'tools/env.sh: GOOGLE_APPLICATION_CREDENTIALS is set but the ADC file is missing: %s (run: gcloud auth application-default login)\n' \
            "$GOOGLE_APPLICATION_CREDENTIALS" >&2
    fi
else
    export _CLARITY_ENV_EXPORTED_ADC=
fi

unset _clarity_project _clarity_project_ours _clarity_config _clarity_config_ours
unset _clarity_adc _clarity_adc_ours _clarity_home _clarity_label _clarity_gcp
unset -f _clarity_exported_value _clarity_is_own _clarity_repair_label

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
