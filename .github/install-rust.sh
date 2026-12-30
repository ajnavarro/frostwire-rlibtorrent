#!/usr/bin/env bash
# Select the toolchain for this job, including commands without a +toolchain override.
set -eu
RUSTUP_PERMIT_COPY_RENAME=1 rustup toolchain install "$@" --profile minimal --no-self-update
rustup default "$1"

if [[ $RUNNER_OS == Windows ]]; then
    cargo_home="$USERPROFILE\.cargo"
else
    cargo_home="$HOME/.cargo"
fi
{
    echo "CARGO_HOME=${CARGO_HOME:-$cargo_home}"
    echo "CARGO_INCREMENTAL=${CARGO_INCREMENTAL-0}"
    echo "CARGO_TERM_COLOR=${CARGO_TERM_COLOR-always}"
} >> "$GITHUB_ENV"
