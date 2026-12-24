#!/bin/sh
set -eu
cd "$(dirname "$0")"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
mkdir -p build/release
docker run --rm -v "$PWD":/source:ro -v "$PWD/build/release":/out -e OWNER="$(id -u):$(id -g)" -e VERSION="$version" rust:1.100.1-alpine3.25 sh -eu -c '
  apk add --quiet musl-dev gcc make tar
  mkdir -p /work /tmp/kashf
  cd /source
  cp -r Cargo.toml Cargo.lock src data examples /work/
  cp -r LICENSE LICENSES NOTICES.txt SOURCES.md /tmp/kashf/
  cd /work
  cargo build --release --locked --quiet --bin kashf
  cp target/release/kashf /tmp/kashf/
  chmod -R u=rwX,go=rX /tmp/kashf
  cd /tmp
  tar --sort=name --mtime=@1767225600 --owner=0 --group=0 --numeric-owner -cf - kashf | gzip -9n > "/out/kashf-$VERSION-x86_64.tar.gz"
  chown "$OWNER" "/out/kashf-$VERSION-x86_64.tar.gz"
'
sha256sum "build/release/kashf-$version-x86_64.tar.gz"
