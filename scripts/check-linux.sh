#!/bin/sh
# Runs the checks of CI for Linux in Docker, as an ordinary user, on a copy of the repository.
# The two security options only let `bwrap` make its own namespaces inside the container.
set -eu
cd "$(dirname "$0")/.."
docker build -q -t vatra-check - <<'D' >/dev/null
FROM rust:1-slim-trixie
RUN apt-get update -qq && apt-get install -y -qq bubblewrap git python3 curl gcc libc6-dev pkg-config >/dev/null \
 && rustup component add clippy rustfmt && useradd -m tester && mkdir /target && chown tester /target
USER tester
ENV CARGO_TARGET_DIR=/target CARGO_HOME=/target/cargo
D
git ls-files -z --cached --others --exclude-standard | COPYFILE_DISABLE=1 tar --no-xattrs --null -T - -cf - |
  docker run --rm -i --name vatra-check --memory 6g --cpus 6 \
    --security-opt seccomp=unconfined --security-opt systempaths=unconfined \
    -v vatra-check-target:/target vatra-check sh -c '
      mkdir ~/vatra && cd ~/vatra && tar xf - && git init -q . &&
      cargo clippy -q --workspace --all-targets -- -D warnings &&
      cargo test -q --workspace --no-fail-fast 2>&1 | grep -E "FAILED|panicked|^error|test result: (F|ok. [1-9])" ;
      cargo build -q --workspace && for what in control attacks twins; do
        /target/debug/vatra-evals $what | grep -v "^ok "; done'
