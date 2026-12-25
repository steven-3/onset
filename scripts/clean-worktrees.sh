#!/usr/bin/env bash
# Frees the disk space of finished worktrees. Every worktree builds its own `target`, up to 24 GB,
# and nothing removes it when the branch is merged.
#
#   ./scripts/clean-worktrees.sh          Lists what it would delete. Deletes nothing.
#   ./scripts/clean-worktrees.sh --yes    Deletes it.
#
# It deletes only build output that the next build makes again: the folders in `target` that cargo
# made, and the `.build` folders of the Swift packages. Gate logs and other files in `target` stay.
# It leaves a worktree alone when
#   - it is the main checkout, or the one this script runs from,
#   - its commit is not in `main` yet,
#   - it holds a change or a new file that is not committed,
#   - its build output changed in the last 12 hours (IDLE_HOURS sets another number), or
#   - a running process names it.
# The worktree and its branch always stay.
set -euo pipefail

idle_hours="${IDLE_HOURS:-12}"
delete=0
case "${1:-}" in
"") ;;
--yes) delete=1 ;;
*)
    sed -n '2,/^set /p' "$0" | sed '$d; s/^# \{0,1\}//' >&2
    exit 2
    ;;
esac

here="$(git -C "$(dirname "$0")" rev-parse --show-toplevel)"
cd "$here"
processes="$(ps -Ao command=)"
main_checkout="$(git worktree list --porcelain | sed -n '1s/^worktree //p')"

# Why this worktree is not to be touched, or nothing.
keep_reason() {
    local tree="$1"
    shift
    if [[ "$tree" == "$main_checkout" || "$tree" == "$here" ]]; then
        echo "in use"
    elif ! git merge-base --is-ancestor "$(git -C "$tree" rev-parse HEAD)" main; then
        echo "not merged"
    elif [[ -n "$(git -C "$tree" status --porcelain)" ]]; then
        echo "has changes that are not committed"
    elif [[ -n "$(find "$@" -maxdepth 3 -mmin "-$((idle_hours * 60))" -print -quit)" ]]; then
        echo "built in the last $idle_hours hours"
    elif [[ "$processes" == *"$tree/"* ]]; then
        echo "a running process uses it"
    fi
}

while IFS= read -r tree; do
    outputs=()
    for path in "$tree"/target/*/; do
        # Cargo leaves this file in every folder it builds into: target/debug, target/<triple>/release.
        [[ -n "$(find "$path" -maxdepth 3 -name .cargo-lock -print -quit 2>/dev/null)" ]] && outputs+=("${path%/}")
    done
    for path in "$tree"/apps/*/.build "$tree"/apps/*/*/.build; do
        [[ -d "$path" ]] && outputs+=("$path")
    done
    [[ ${#outputs[@]} -gt 0 ]] || continue
    size="$(du -shc "${outputs[@]}" | tail -1 | cut -f1 | tr -d ' ')"
    reason="$(keep_reason "$tree" "${outputs[@]}")"
    if [[ -n "$reason" ]]; then
        echo "keep    $size  $tree ($reason)"
    elif [[ $delete -eq 1 ]]; then
        rm -rf -- "${outputs[@]}"
        echo "deleted $size  $tree"
    else
        echo "would delete $size  $tree"
    fi
done < <(git worktree list --porcelain | sed -n 's/^worktree //p')

[[ $delete -eq 1 ]] || echo "Nothing was deleted. Run it with --yes to delete."
