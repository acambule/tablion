#!/bin/sh
# Builds the RPM of Tablion from the working tree: ./packaging/build-rpm.sh
#
# It collects the license texts, copies the project (without the old Python version, build
# output and git data), vendors the Rust crates into the copy so that the build needs no
# network, and runs rpmbuild. Everything lands in src/dist/rpm; the package is in
# src/dist/rpm/RPMS. Needs: cargo, rpmbuild, tar, gzip.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$root/src/Cargo.toml" | head -n 1)
[ -n "$version" ] || { echo "no version in src/Cargo.toml" >&2; exit 1; }
top="$root/src/dist/rpm"
stage="$top/stage/tablion-$version"

echo "== license texts"
(cd "$root/src" && cargo xtask licenses)

echo "== source archive for $version"
rm -rf "$top"
mkdir -p "$stage" "$top/SOURCES" "$top/SPECS" "$top/BUILD" "$top/RPMS" "$top/SRPMS" "$top/BUILDROOT"
tar -C "$root" \
    --exclude=./.git --exclude=./tablion-legacy --exclude=./spikes --exclude=./.claude \
    --exclude=./src/target --exclude=./src/dist --exclude=./src/src --exclude=./src/vendor \
    -cf - . | tar -C "$stage" -xf -
(cd "$stage/src" && cargo vendor --locked vendor > /dev/null)
tar -C "$top/stage" -czf "$top/SOURCES/tablion-$version.tar.gz" "tablion-$version"
rm -rf "$top/stage"
cp "$root/packaging/tablion.spec" "$top/SPECS/"

echo "== rpmbuild"
# A machine with rustup has no `cargo` package in the rpm database; the build itself works.
nodeps=""
rpm -q cargo > /dev/null 2>&1 || {
    echo "(cargo is not an installed package: dependencies are not checked)"
    nodeps="--nodeps"
}
rpmbuild -ba $nodeps \
    --define "_topdir $top" \
    --define "tablion_version $version" \
    "$top/SPECS/tablion.spec"
echo "== done"
find "$top/RPMS" "$top/SRPMS" -name '*.rpm'
