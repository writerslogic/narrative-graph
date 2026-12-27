#!/bin/sh
set -eu

cd "$(dirname "$0")/../../.."
host=$(rustc -vV | awk '/^host:/ {print $2}')
profdata="$(rustc --print sysroot)/lib/rustlib/$host/bin/llvm-profdata"
if [ ! -x "$profdata" ]; then
    echo "Install the Rust profiling tools with rustup component add llvm-tools-preview" >&2
    exit 1
fi

out="$PWD/target/pgo"
mkdir -p "$out"
work=$(mktemp -d "$out/profile.XXXXXXXX")
trap 'rm -rf "$work"' EXIT

build() {
    CARGO_ENCODED_RUSTFLAGS="$1" cargo build --release --locked --features cli --bin narrative-graph \
        --target "$host" --target-dir "$2"
}

build "-Cprofile-generate=$work/raw$(printf '\037')-Cllvm-args=-vp-counters-per-site=16" "$out/instrumented"
"$out/instrumented/$host/release/narrative-graph" document tests/corpus/1342.txt >/dev/null
"$profdata" merge -o "$work/profile.profdata" "$work/raw"
build "-Cprofile-use=$work/profile.profdata" "$out"
echo "$out/$host/release/narrative-graph"
