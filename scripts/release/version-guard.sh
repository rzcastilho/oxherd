#!/bin/sh
# Fail unless TAG is "v" plus the [package] version of Cargo.toml (default: ./Cargo.toml).
# Exact string comparison: no semver parsing, no trimming (spec 025 contracts/release-scripts.md §2).
set -eu

if [ $# -lt 1 ] || [ -z "$1" ]; then
    echo "usage: version-guard.sh TAG [CARGO_TOML]" >&2
    exit 2
fi

tag=$1
file=${2:-Cargo.toml}

# version.sh prints its own three-line error and exits 1 when the version cannot be read.
version=$(sh "$(dirname "$0")/version.sh" "$file")

case $tag in
v*)
    want=${tag#v}
    if [ "$want" = "$version" ]; then
        echo "tag $tag matches the package version $version"
        exit 0
    fi
    ;;
*)
    want=
    ;;
esac

if [ -n "$want" ]; then
    next="set version = \"$want\" in Cargo.toml and tag that commit, or push the tag v$version"
else
    next="push a tag named v$version"
fi
{
    echo "error: the tag $tag does not match the package version $version in Cargo.toml"
    echo "unchanged: nothing was built or published"
    echo "next: $next"
} >&2
exit 1
