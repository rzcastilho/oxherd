#!/bin/sh
# Pass only when BINARY --version exits 0 and prints exactly "oxherd VERSION" and one LF
# (spec 025 contracts/release-scripts.md §5).
set -eu

if [ "$#" -ne 2 ] || [ -z "$1" ] || [ -z "$2" ]; then
    echo "usage: check-binary.sh BINARY VERSION" >&2
    exit 2
fi

binary=$1
version=$2

out=$(mktemp)
trap 'rm -f "$out"' EXIT

code=0
"$binary" --version </dev/null >"$out" 2>/dev/null || code=$?

# $(...) strips trailing newlines, so compare against a sentinel to keep the exact bytes.
actual=$(cat "$out"; echo x)
actual=${actual%x}
expected=$(printf 'oxherd %s\nx' "$version")
expected=${expected%x}

if [ "$code" -eq 0 ] && [ "$actual" = "$expected" ]; then
    echo "$binary --version printed oxherd $version"
    exit 0
fi

first=$(sed -n '1p' "$out")
{
    echo "error: $binary --version printed \"$first\" with exit code $code, expected \"oxherd $version\""
    echo "unchanged: nothing was packaged or published"
    echo "next: check the build of this target and the version in Cargo.toml"
} >&2
exit 1
