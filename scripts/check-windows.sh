#!/bin/sh
# Compiles and lints everything for Windows in Docker, tests included. It runs nothing: whether the
# tests pass on Windows is shown only by CI.
set -eu
cd "$(dirname "$0")/.."
docker build -q -t pahreba-check-windows - <<'D' >/dev/null
FROM rust:1-slim-trixie
RUN apt-get update -qq && apt-get install -y -qq gcc libc6-dev gcc-mingw-w64-x86-64 >/dev/null \
 && rustup component add clippy && rustup target add x86_64-pc-windows-gnu \
 && useradd -m tester && mkdir /target && chown tester /target
USER tester
ENV CARGO_TARGET_DIR=/target CARGO_HOME=/target/cargo
D
git ls-files -z --cached --others --exclude-standard | COPYFILE_DISABLE=1 tar --no-xattrs --null -T - -cf - |
  docker run --rm -i --name pahreba-check-windows --memory 6g --cpus 6 \
    -v pahreba-check-windows-target:/target pahreba-check-windows sh -c '
      mkdir ~/pahreba && cd ~/pahreba && tar xf - &&
      cargo clippy -q --workspace --all-targets --target x86_64-pc-windows-gnu -- -D warnings' && echo "ok"
