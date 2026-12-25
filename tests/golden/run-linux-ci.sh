#!/usr/bin/env bash
# Run from the repository root. Set RUST_TOOLCHAIN to the desired installed version.
set -euo pipefail
cmd=(cargo)
if [[ -n ${RUST_TOOLCHAIN:-} ]]; then cmd+=("+$RUST_TOOLCHAIN"); fi
flags=$(awk '/^flags[[:space:]]+: / { sub(/^[^:]*:[[:space:]]+/, ""); print; exit }' /proc/cpuinfo)
has() { [[ $(uname -m) == x86_64 && " $flags " == *" $1 "* ]]; }
record() {
    printf '%s\n' "$1"
    if [[ -n ${GITHUB_STEP_SUMMARY:-} ]]; then printf '%s\n' "$1" >> "$GITHUB_STEP_SUMMARY"; fi
}
status=0
if "${cmd[@]}" test --locked --all-targets -- --nocapture; then
    record 'PASS: scalar golden matrix, alpha blending, changed-pixel test and existing Rust suite.'
else
    record 'FAIL: scalar golden matrix or another standard Rust test.'
    status=1
fi
run_simd() {
    if "${cmd[@]}" test --locked --test golden "$1" -- --ignored --exact --nocapture; then
        record "PASS: $2 golden matrix."
    else
        record "FAIL: $2 golden matrix."
        status=1
    fi
}
if has avx2; then run_simd avx2_matches_golden AVX2; else record 'SKIP: AVX2 unavailable on this runner.'; fi
if has avx2 && has avx512f && has avx512dq; then run_simd avx512_matches_golden AVX-512; else record 'SKIP: AVX-512F/DQ unavailable on this runner.'; fi
if [[ $(uname -m) == aarch64 ]]; then
    features=$(awk '/^Features[[:space:]]*:/ { sub(/^[^:]*:[[:space:]]+/, ""); print; exit }' /proc/cpuinfo)
    if [[ " $features " == *" asimd "* ]]; then
        run_simd neon_matches_golden NEON
    else
        record 'SKIP: AArch64 NEON/asimd unavailable on this runner.'
    fi
fi
exit "$status"
