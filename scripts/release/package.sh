#!/bin/sh
# Pack BINARY, README.md and QUICKSTART.md into OUTDIR/oxherd-VERSION-TRIPLE.tar.gz and write its
# checksum file (spec 025 contracts/release-scripts.md §4).
set -eu

if [ "$#" -ne 4 ] || [ -z "$1" ] || [ -z "$2" ] || [ -z "$3" ] || [ -z "$4" ]; then
    echo "usage: package.sh BINARY VERSION TRIPLE OUTDIR" >&2
    exit 2
fi

binary=$1
version=$2
triple=$3
outdir=$4

here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)

fail() {
    {
        echo "error: $1"
        echo "unchanged: no archive was written to $outdir"
        echo "next: $2"
    } >&2
    exit 1
}

[ -f "$binary" ] || fail "the binary $binary does not exist" "build it with cargo build --release --locked --target $triple"
[ -f "$root/README.md" ] || fail "README.md was not found in $root" "run the script from a full checkout"
[ -f "$root/QUICKSTART.md" ] || fail "QUICKSTART.md was not found in $root" "run the script from a full checkout"

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT

cp "$binary" "$stage/oxherd"
chmod 0755 "$stage/oxherd"
cp "$root/README.md" "$root/QUICKSTART.md" "$stage/"

name="oxherd-$version-$triple.tar.gz"
mkdir -p "$outdir"
# Write beside the target and rename, so a failed tar leaves nothing under the final name.
COPYFILE_DISABLE=1 tar -czf "$stage/$name" -C "$stage" oxherd README.md QUICKSTART.md
mv "$stage/$name" "$outdir/$name"

checksum_file=$(sh "$here/checksum.sh" "$outdir/$name")

echo "$outdir/$name"
echo "$checksum_file"
