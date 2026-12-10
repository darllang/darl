#!/usr/bin/env bash
# Decides which jobs a manual CI run needs. An area runs when a file it
# reads changed since the last run in which every one of its jobs passed,
# or when no such run is known; a run where they were skipped or one failed
# does not count. Reads FULL, BINDINGS, BRANCH, and GH_TOKEN; writes
# `<area>=true|false` lines to $GITHUB_OUTPUT.
set -euo pipefail

# =============================================================================
# Settings
# =============================================================================

WORKFLOW="ci.yml"
# How many earlier finished runs to search for one where an area passed.
RUNS_TO_SEARCH=30
# Files every area reads: the make targets and the workflow itself.
SHARED_PATHS='^(Makefile|\.github/)'
RUST_PATHS='^(crates/|Cargo\.(toml|lock)$)'
EDITOR_PATHS='^editors/'
BINDING_PATHS='^(bindings/|crates/|Cargo\.(toml|lock)$|Package\.swift$)'
# The start of the names of each area's jobs in ci.yml.
RUST_JOB="Rust"
EDITOR_JOB="Editor"
BINDING_JOB="Binding"

info() { echo "[changed-areas] $1"; }

# =============================================================================
# Decisions
# =============================================================================

# The commit of the latest finished run in which jobs named $1... ran and
# all passed; nothing when there is none.
last_passed() {
    local job="$1" run sha outcomes
    while read -r run sha; do
        outcomes="$(gh run view "$run" --json jobs \
            --jq '.jobs[] | "\(.conclusion) \(.name)"' | grep -E "^[a-z_]+ $job" || true)"
        if [[ -n "$outcomes" ]] && ! grep -qv '^success ' <<<"$outcomes"; then
            echo "$sha"
            return 0
        fi
    done < <(gh run list --workflow "$WORKFLOW" --branch "$BRANCH" --status completed \
        --limit "$RUNS_TO_SEARCH" --json databaseId,headSha \
        --jq '.[] | "\(.databaseId) \(.headSha)"')
    return 0
}

# Whether the area whose job is named $1... and which reads the files
# matching $2 needs to run.
needs_run() {
    local job="$1" paths="$2" base changed
    if [[ "$FULL" == "true" ]]; then
        info "$job: a full run was asked for"
        return 0
    fi
    base="$(last_passed "$job")"
    if [[ -z "$base" ]] || ! git cat-file -e "$base^{commit}" 2>/dev/null; then
        info "$job: no earlier passing run in this history"
        return 0
    fi
    changed="$(git diff --name-only "$base" HEAD)"
    if grep -Eq "$paths|$SHARED_PATHS" <<<"$changed"; then
        info "$job: files changed since ${base:0:12}"
        return 0
    fi
    info "$job: nothing it reads changed since ${base:0:12}"
    return 1
}

# Writes whether area $1, with job $2... reading files matching $3, runs.
decide() {
    local area="$1" job="$2" paths="$3"
    if needs_run "$job" "$paths"; then
        echo "$area=true" >>"$GITHUB_OUTPUT"
    else
        echo "$area=false" >>"$GITHUB_OUTPUT"
    fi
}

# =============================================================================
# Main
# =============================================================================

decide rust "$RUST_JOB" "$RUST_PATHS"
decide editors "$EDITOR_JOB" "$EDITOR_PATHS"
if [[ "$BINDINGS" == "true" ]]; then
    decide bindings "$BINDING_JOB" "$BINDING_PATHS"
else
    info "$BINDING_JOB: not asked for"
    echo "bindings=false" >>"$GITHUB_OUTPUT"
fi
