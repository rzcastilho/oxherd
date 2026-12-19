#!/bin/sh
# Write ARCHIVE.sha256 next to ARCHIVE: one line "<sha256>  <base name>" (spec 025 contracts/release-scripts.md §3).
set -eu

if [ "$#" -ne 1 ] || [ -z "$1" ]; then
    echo "usage: checksum.sh ARCHIVE" >&2
    exit 2
fi

archive=$1

fail() {
    {
        echo "error: $1"
        echo "unchanged: no checksum file was written"
        echo "next: $2"
    } >&2
    exit 1
}

[ -f "$archive" ] || fail "the archive $archive does not exist" "build the archive with package.sh first"

if command -v sha256sum >/dev/null 2>&1; then
    sum() { sha256sum "$1"; }
elif command -v shasum >/dev/null 2>&1; then
    sum() { shasum -a 256 "$1"; }
else
    fail "neither sha256sum nor shasum was found on PATH" "install coreutils or perl's shasum"
fi

dir=$(dirname "$archive")
name=$(basename "$archive")
checksum_file="$archive.sha256"

# Hash from the archive's directory on the base name, so the file verifies where it is unpacked.
line=$(cd "$dir" && sum "$name") || fail "the checksum of $archive could not be computed" "check that the archive is readable"
# Keep only digest and name: some tools prefix the line with a backslash or mark binary mode with "*".
digest=${line%% *}
printf '%s  %s\n' "$digest" "$name" >"$checksum_file"

echo "$checksum_file"
