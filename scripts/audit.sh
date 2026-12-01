#!/usr/bin/env bash
# Runs every slow check at once, without stopping at the first failure, and
# writes a summary. It may take hours. See docs/deferred-checks.md for what
# it cannot check by itself.
#
#   scripts/audit.sh            # 20,000 cases per property
#   CASES=2000 scripts/audit.sh # a shorter search
set -u
cd "$(dirname "$0")/.." || exit 1
export PATH="$HOME/.cargo/bin:$PATH"
export RUST_MIN_STACK="${RUST_MIN_STACK:-67108864}"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target/audit}"
cases="${CASES:-20000}"
out="target/audit-report"
mkdir -p "$out"
summary="$out/summary.txt"
: > "$summary"
failed=0

check() {
    local name="$1" start=$SECONDS result=ok
    shift
    "$@" > "$out/$name.log" 2>&1 || { result=FAILED; failed=1; }
    printf '%-24s %-7s %5ss\n' "$name" "$result" "$((SECONDS - start))" | tee -a "$summary"
}

check format cargo fmt --all --check
check clippy cargo clippy --workspace --all-targets -- -D warnings
check tests cargo test --workspace
check tests-release cargo test --workspace --release
if cargo deny --version > /dev/null 2>&1; then
    check dependencies cargo deny check
else
    echo "dependencies             SKIPPED (cargo-deny is not installed)" | tee -a "$summary"
fi
check measure cargo run --release -p woop-term --example measure
export PROPTEST_CASES="$cases"
check search-term-release cargo test --release -p woop-term --test robustness
check search-app-release cargo test --release -p woop-app -p woop-config
check search-term-debug cargo test -p woop-term --test robustness
check search-app-debug cargo test -p woop-app -p woop-config

echo "Report: $out"
exit "$failed"
