#!/bin/sh
# Print the version of the [package] table of a Cargo.toml (default: ./Cargo.toml).
# Reads text only, so it needs no Rust toolchain (spec 025 contracts/release-scripts.md §1).
set -eu

file=${1:-Cargo.toml}

version=
if [ -f "$file" ] && [ -r "$file" ]; then
    version=$(awk '
        /^[ \t]*\[/ { in_package = ($0 ~ /^[ \t]*\[package\][ \t]*(#.*)?$/); next }
        in_package && /^[ \t]*version[ \t]*=[ \t]*"/ {
            value = $0
            sub(/^[ \t]*version[ \t]*=[ \t]*"/, "", value)
            sub(/".*$/, "", value)
            print value
            exit
        }
    ' "$file")
fi

if [ -z "$version" ]; then
    {
        echo "error: the package version could not be read from $file"
        echo "unchanged: nothing was built or published"
        echo 'next: set version = "<x.y.z>" in the [package] table of Cargo.toml'
    } >&2
    exit 1
fi

echo "$version"
