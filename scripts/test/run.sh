#!/usr/bin/env bash
# The bundled checks of docs/branching.md ("Order of work", step 3) as one command: every stage
# runs, writes its full output to target/test-logs/<stage>.log, and prints one line; for a stage
# that failed, only what matters is printed (the compiler errors, the failed tests with their
# panic message) and where the full log is. The exit status is non-zero when any stage failed.
#
#   scripts/test/run.sh [--quick] [--since REF] [-p CRATE]... [--skip STAGE]... [--fast-fail]
#
#   --quick      only the crates whose files changed since REF (default: main), by `-p`; the
#                crates that depend on them are NOT included, so this is for the loop while you
#                develop, not the gate. Stages that look at the whole repository are skipped.
#   -p CRATE     only these crates (as for cargo); implies --quick's narrowing, not its skips
#   --skip STAGE one of: fmt layers parity assets clippy test doc (repeatable)
#   --fast-fail  stop at the first stage that fails (default: run them all, so one run shows
#                everything that is wrong)
#
# Same checks as `cargo xtask ci` (CI uses them too), with the per-stage log and the short report.
# Tests run with cargo-nextest when it is installed (.bin/cargo/bin or on PATH): it runs the tests
# of all crates in one pool, which is faster, and shows the output of a failed test where it
# failed. Without it, `cargo test --no-fail-fast` is used. Either way a failed test is run once
# more by itself; one that then passes is reported as flaky (it does not fail the run, and it is
# named so it can be fixed), one that fails again is a real failure.
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"
[[ -f .bin/env.sh ]] && . .bin/env.sh

QUICK=0 SINCE=main FASTFAIL=0 PKGS=() SKIP=" "
while [[ $# -gt 0 ]]; do
  case "$1" in
    -h | --help) sed -n '2,/^set -uo/p' "$0" | sed '$d'; exit 0 ;;
    --quick) QUICK=1; shift ;;
    --since) SINCE="${2:-}"; shift 2 ;;
    -p) PKGS+=("${2:-}"); shift 2 ;;
    --skip) SKIP="$SKIP${2:-} "; shift 2 ;;
    --fast-fail) FASTFAIL=1; shift ;;
    *) echo "error: unknown option: $1 (see --help)" >&2; exit 2 ;;
  esac
done

LOGS="$ROOT/target/test-logs"
mkdir -p "$LOGS"

# The crates that changed: crates/<dir> and apps/<dir>, by the package name in their Cargo.toml.
if [[ $QUICK -eq 1 && ${#PKGS[@]} -eq 0 ]]; then
  base="$(git merge-base HEAD "$SINCE" 2>/dev/null || echo "$SINCE")"
  dirs="$( { git diff --name-only "$base" --; git ls-files --others --exclude-standard; } | awk -F/ '($1=="crates"||$1=="apps"||$1=="xtask"||$1=="plugins") && NF>2 {print $1"/"$2} $1=="xtask" {print "xtask"}' | sort -u)"
  for d in $dirs; do
    name="$(sed -n '/^\[package\]/,/^\[/{s/^name *= *"\(.*\)"/\1/p;}' "$d/Cargo.toml" 2>/dev/null | head -1)"
    [[ -n "$name" ]] && PKGS+=("$name")
  done
  if [[ ${#PKGS[@]} -eq 0 ]]; then echo "nothing changed since $SINCE: no crate to check"; exit 0; fi
fi
if [[ ${#PKGS[@]} -gt 0 ]]; then
  SCOPE=(); for p in "${PKGS[@]}"; do SCOPE+=(-p "$p"); done
  [[ $QUICK -eq 1 ]] && SKIP="$SKIP layers parity assets "
  echo "crates: ${PKGS[*]}"
else
  SCOPE=(--workspace)
fi

RESULTS=() FAILED=0
now() { date +%s; }

# stage <name> <command...>: run it, log it, print one line. Returns the command's status.
stage() {
  local name="$1"; shift
  if [[ "$SKIP" == *" $name "* ]]; then RESULTS+=("skipped  $name"); return 0; fi
  local t0 log="$LOGS/$name.log" rc
  t0="$(now)"
  printf '%-8s ' "$name"
  "$@" >"$log" 2>&1; rc=$?
  local secs=$(( $(now) - t0 ))
  if [[ $rc -eq 0 ]]; then
    echo "ok       (${secs}s)"; RESULTS+=("ok       $name (${secs}s)")
  else
    echo "FAILED   (${secs}s)  full log: ${log#"$ROOT/"}"; RESULTS+=("FAILED   $name (${secs}s)")
    FAILED=1
    show_failure "$name" "$log"
    [[ $FASTFAIL -eq 1 ]] && finish
  fi
  return $rc
}

# The part of a failed stage's log that says what is wrong.
show_failure() {
  local name="$1" log="$2"
  case "$name" in
    fmt) grep -E '^Diff in ' "$log" | head -20 | sed 's/^/    /' ;;
    clippy) awk '/^(warning|error)(\[|:)/ && !/generated [0-9]+ warning|unused workspace|unused field|patch `/ {p=1; n=0} p {print "    " $0; n++} n>=12 {p=0}' "$log" | head -80 ;;
    test) grep -E '^(error(\[|:)|---- .* stdout ----|thread .* panicked|  (left|right):|assertion|FAIL |    FAIL|failures:)|^    [a-z_:0-9]+$|test result: FAILED' "$log" | head -60 | sed 's/^/    /' ;;
    *) tail -15 "$log" | sed 's/^/    /' ;;
  esac
  echo
}

finish() {
  echo
  printf '%s\n' "${RESULTS[@]}"
  if [[ ${#FLAKY[@]} -gt 0 ]]; then
    echo
    echo "flaky (failed once, passed alone): ${FLAKY[*]}"
  fi
  echo
  if [[ $FAILED -eq 0 ]]; then echo "all stages passed"; else echo "FAILED: see the logs in ${LOGS#"$ROOT/"}/"; fi
  exit $FAILED
}

FLAKY=()

run_tests() {
  if command -v cargo-nextest >/dev/null 2>&1; then
    cargo nextest run "${SCOPE[@]}" --lib --bins --tests --no-fail-fast --status-level fail --final-status-level fail --failure-output immediate-final
  else
    cargo test "${SCOPE[@]}" --lib --bins --tests --no-fail-fast
  fi
}

# A failed test is run once more by itself: it passes, it was flaky; it fails again, it is real.
retry_failed() {
  local log="$LOGS/test.log" names real=() n
  names="$( { sed -n 's/^test \(.*\) \.\.\. FAILED$/\1/p' "$log"; sed -n 's/^ *FAIL \[[^]]*\] [^ ]* \(.*\)$/\1/p' "$log"; } | sort -u)"
  [[ -z "$names" ]] && return 1
  for n in $names; do
    if cargo test "${SCOPE[@]}" -- --exact "$n" >"$LOGS/retry.log" 2>&1 && grep -q '^test .* ok$' "$LOGS/retry.log"; then
      FLAKY+=("${n##*::}")
    else
      real+=("$n")
    fi
  done
  [[ ${#real[@]} -eq 0 ]]
}

stage fmt cargo fmt --all -- --check
stage layers cargo xtask layers
stage parity cargo xtask parity
stage assets cargo xtask assets
stage clippy cargo clippy "${SCOPE[@]}" --all-targets -- -D warnings
if ! stage test run_tests; then
  # The stage already printed; if every failure passes alone the run is not failed.
  if retry_failed; then
    FAILED=0
    for i in "${!RESULTS[@]}"; do [[ "${RESULTS[$i]}" == "FAILED   test"* ]] && RESULTS[$i]="flaky    test (passed on a second run)"; done
    # Other stages' failures stay.
    for r in "${RESULTS[@]}"; do [[ "$r" == FAILED* ]] && FAILED=1; done
  fi
fi
stage doc cargo test "${SCOPE[@]}" --doc
finish
