#!/bin/sh
# apps/window: a shell start-up file that leaves a program running keeps person_path waiting for it,
# past its time limit of 5 s. Compiles the two functions as they are, without Tauri. Run from the repository root.
set -eu
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
{
  printf 'use std::{ffi::{OsStr, OsString}, io::Read, iter, path::Path, process::{Child, Command, Stdio}, sync::mpsc, thread, time::{Duration, Instant}};\n'
  printf '#[derive(Debug)] pub enum Failure { NoAnswer }\nconst MAX_ANSWER: u64 = 64 * 1024;\nconst SILENCE: Duration = Duration::from_millis(500);\n'
  sed -n '/^pub(crate) fn finish/,/^}/p' apps/window/src/link.rs
  sed -n '/^const BARE/p;/^const LIMIT/p;/^pub fn person_path/,/^}/p' apps/window/src/program.rs
  cat <<'RS'
fn main() {
    let shell = std::env::args_os().nth(1).unwrap();
    let start = Instant::now();
    let path = person_path(Some(BARE.into()), Some(&shell));
    println!("took {:.1} s, PATH = {path:?}", start.elapsed().as_secs_f64());
    std::process::exit(i32::from(start.elapsed() > Duration::from_secs(10)));
}
RS
} > "$tmp/main.rs"
rustc --edition 2024 -A warnings -o "$tmp/check" "$tmp/main.rs"
# Like a shell whose start-up file starts an agent or a watcher in the background.
printf '#!/bin/sh\n/bin/sleep 20 &\neval "$2"\n' > "$tmp/shell"; chmod 755 "$tmp/shell"
"$tmp/check" "$tmp/shell"
