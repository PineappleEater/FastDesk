#!/usr/bin/env bash
# Run the existing test in a new process each time. Never retry a failed round.
set -euo pipefail
cd "$(dirname "$0")/.."

test_name=session::tests::direct_datagram_sink_sustains_high_fps_without_timer_sleep
log=$(mktemp)
trap 'rm -f "$log"' EXIT
for round in {1..10}; do
  echo "Core loopback round $round/10"
  cargo test -p fastdesk-core-proto --lib "$test_name" -- --exact --nocapture 2>&1 | tee "$log"
  # Cargo also exits successfully when a filter matches no tests.
  if ! grep -Fq 'test result: ok. 1 passed' "$log" ||
     ! grep -Eq 'direct datagram: received=60 elapsed=[^ ]+ .*fallbacks=0 ' "$log"; then
    echo "Missing passing 60-frame datagram measurement in round $round" >&2
    exit 1
  fi
  if [[ -n "${GITHUB_STEP_SUMMARY:-}" ]]; then
    sed -n "s/.*direct datagram: received=60 elapsed=\([^ ]*\) .*/- Round $round passed with 60 frames in \1 and zero stream fallbacks./p" "$log" >> "$GITHUB_STEP_SUMMARY"
  fi
done
