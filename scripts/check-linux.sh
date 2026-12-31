#!/bin/sh
# Runs the checks of CI for Linux in Docker, as an ordinary user, on a copy of the repository.
# The two security options only let `bwrap` make its own namespaces inside the container.
set -eu
cd "$(dirname "$0")/.."
docker build -q -t pahreba-check - <<'D' >/dev/null
FROM rust:1-slim-trixie
RUN apt-get update -qq && apt-get install -y -qq bubblewrap git python3 curl gcc make libc6-dev pkg-config \
   bind9-dnsutils netcat-openbsd >/dev/null \
 && rustup component add clippy rustfmt && useradd -m tester && mkdir /target && chown tester /target
USER tester
ENV CARGO_TARGET_DIR=/target CARGO_HOME=/target/cargo
D
git ls-files -z --cached --others --exclude-standard | COPYFILE_DISABLE=1 tar --no-xattrs --null -T - -cf - |
  docker run --rm -i --name pahreba-check --memory 6g --cpus 6 \
    --security-opt seccomp=unconfined --security-opt systempaths=unconfined \
    -v pahreba-check-target:/target pahreba-check sh -c '
      mkdir ~/pahreba && cd ~/pahreba && tar xf - && git init -q . || exit 1
      failed=0
      # Shows only what went wrong, and still ends with an error then.
      check() { hide=$1; shift; "$@" >/tmp/out 2>&1 || failed=1; grep -vE "$hide" /tmp/out; }
      cargo clippy -q --workspace --all-targets -- -D warnings || failed=1
      check "^ *(Compiling|Finished|Running|Doc-tests|Download|Updating|Locking)|\.\.\. ok$|^running|^$|ok\. 0 passed" cargo test --workspace --no-fail-fast
      cargo build -q --workspace || exit 1
      for what in control attacks twins; do check "^ok " /target/debug/pahreba-evals $what; done
      [ $failed = 0 ] && echo "all checks passed" || echo "SOMETHING FAILED"
      exit $failed'
