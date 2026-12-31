#!/bin/bash
# For the Mac workflow: run the ARM tests on whichever kind of ARM Mac GitHub has free. A job can't ask for "either", so
# this starts the workflow once for each kind, keeps the first that gets a machine, and cancels the others. If none
# gets one, it starts them again.
#   GITHUB_REPOSITORY=owner/name GITHUB_REF_NAME=branch tests/mac/first-free.sh macos-26 macos-15
# Its end tells whether the tests passed. Needs `gh` with the right to start and cancel workflow runs.
set -uo pipefail
ROUNDS=4            # GitHub gives up on a job after 15 minutes without a machine
PAUSE=${PAUSE:-10}  # seconds between looks
API=repos/$GITHUB_REPOSITORY/actions
runs=()             # the ones that are not finished as far as we know

rest() { sleep "$PAUSE" & wait $!; } # unlike a plain sleep, this doesn't hold up a signal

ask() { # try a few times: one failed look must not end an hour of waiting
  local answer
  for _ in 1 2 3 4 5; do
    answer=$(gh api "$@") && { printf '%s\n' "$answer"; return; } # a failed one prints an error message as its answer
    sleep "$PAUSE"
  done
  return 1
}

stop_all() { local run; for run in ${runs[@]+"${runs[@]}"}; do gh api -X POST "$API/runs/$run/cancel" > /dev/null 2>&1; done; }
trap stop_all EXIT
trap 'exit 130' INT TERM

start() { # SYSTEM: start it and set $started to the number of the run
  local since found
  since=$(ask "$API/workflows/mac.yml/runs?event=workflow_dispatch&per_page=1" --jq '.workflow_runs[0].id // 0') || return
  gh api -X POST "$API/workflows/mac.yml/dispatches" -f "ref=$GITHUB_REF_NAME" -f "inputs[arm]=$1" || return
  for _ in $(seq 1 30); do
    rest
    found=$(ask "$API/workflows/mac.yml/runs?event=workflow_dispatch&per_page=20" --jq \
      "[.workflow_runs[] | select(.id > $since and .head_branch == \"$GITHUB_REF_NAME\" and .display_title == \"ARM tests on $1\")][0].id // empty")
    [ -z "$found" ] || { started=$found; return 0; }
  done
  echo "the run for $1 never appeared"; return 1
}

for round in $(seq 1 $ROUNDS); do
  runs=()
  for system in "$@"; do
    start "$system" || exit 1
    runs+=("$started")
    echo "$(date -u +%H:%M) round $round: asked for $system, https://github.com/$GITHUB_REPOSITORY/actions/runs/$started"
  done
  waiting=("${runs[@]}") winner=""
  while [ ${#waiting[@]} -gt 0 ] && [ -z "$winner" ]; do
    rest
    still=()
    for run in "${waiting[@]}"; do
      state=$(ask "$API/runs/$run/jobs" --jq '[.jobs[] | select(.conclusion != "skipped")][0] | if (.runner_name // "") != "" then "machine" else .status end') || exit 1
      case $state in
        machine) winner=$run; break ;;
        completed) ;;
        *) still+=("$run") ;;
      esac
    done
    waiting=(${still[@]+"${still[@]}"})
  done
  if [ -z "$winner" ]; then echo "$(date -u +%H:%M) GitHub had no ARM Mac"; continue; fi

  for run in "${runs[@]}"; do [ "$run" = "$winner" ] || gh api -X POST "$API/runs/$run/cancel" > /dev/null 2>&1; done
  runs=("$winner")
  url=https://github.com/$GITHUB_REPOSITORY/actions/runs/$winner
  echo "$(date -u +%H:%M) got one: $url"
  while state=$(ask "$API/runs/$winner" --jq '.status + " " + (.conclusion // "")') && [[ $state != completed* ]]; do rest; done
  [[ $state == completed* ]] || exit 1
  runs=()
  ask "$API/runs/$winner/jobs" --jq '.jobs[] | select(.conclusion != "skipped") | .name + ": " + .conclusion, (.steps[] | "  " + .name + ": " + (.conclusion // "-"))'
  [ -z "${GITHUB_STEP_SUMMARY:-}" ] || echo "ARM tests: ${state#completed }, $url" >> "$GITHUB_STEP_SUMMARY"
  [ "$state" = "completed success" ]; exit
done
runs=()
echo "no ARM Mac in $ROUNDS rounds; try later, or use CircleCI (docs/CI.md)"
exit 1
