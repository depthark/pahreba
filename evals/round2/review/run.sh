#!/bin/sh
# The failing checks of docs/crisp/0.1/4-review.md. macOS. Each line "exit 1" means the finding is still there.
# Temporary HOME folders, invented data, the scripted model. Disk images are small and detached again.
cd "$(dirname "$0")/../../.." || exit 1
export CARGO_INCREMENTAL=0 PYTHONDONTWRITEBYTECODE=1 STAYPUT_REPO="$PWD"
cargo build -p stayput-cli -p stayput-evals --bins --examples || exit 1
export STAYPUT="$PWD/target/debug/stayput" PERF="$PWD/target/debug/examples/perf"
for check in full_disk_protected huge_protected_file commit_during_command secrets_in_history link_on_other_disk; do
  echo "== $check"; python3 "evals/round2/review/$check.py"; echo "exit $?"
done
echo "== window_path_hang"; sh evals/round2/review/window_path_hang.sh; echo "exit $?"
echo "== git-pack (test)"
git apply evals/round2/review/git-pack.patch && cargo test -p stayput-core --test review2 -- --ignored; echo "exit $?"
git apply -R evals/round2/review/git-pack.patch
