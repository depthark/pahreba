#!/bin/sh
# Builds the program for this computer, tries it, and packs it with its licences into target/packages.
# Needs Rust and Bun. Nothing is published.
set -eu
cd "$(dirname "$0")/.."

[ -f apps/app/dist/index.html ] || { echo "build the app first: bun install && bun run build" >&2; exit 1; }
cargo build --release --locked -p stayput-cli
target=$(rustc -vV | sed -n 's/^host: //p')
version=$(cargo metadata --no-deps --format-version 1 | sed 's/.*"name":"stayput-cli","version":"\([^"]*\)".*/\1/')
case "$target" in *windows*) end=.exe ;; *) end= ;; esac
program=$PWD/target/release/stayput$end

# It has to work where nothing of this repository is: an empty home folder and an empty project.
try=$(mktemp -d)
trap 'rm -rf "$try"' EXIT
mkdir "$try/home" "$try/project"
run() { (cd "$try/project" && HOME="$try/home" USERPROFILE="$try/home" STAYPUT_LANG=en "$program" "$@"); }
[ "$(run --version)" = "stayput $version" ] || { echo "wrong version: $(run --version)" >&2; exit 1; }
# Without a model it ends with an error, and that is right here.
run doctor --json >"$try/doctor" || true
case "$target" in
  *windows*) wanted=false ;; # No sandbox there yet: it has to say so.
  *) wanted=true ;;
esac
grep -q "\"check\":\"sandbox\",\"ok\":$wanted" "$try/doctor" || { cat "$try/doctor" >&2; exit 1; }
address=$(run app --no-browser | grep -o 'http://[^ ]*' | head -1)
page=$(curl -fsS "${address%%#*}" || true)
run app --close >/dev/null
case "$page" in *"<title>Stayput"*) ;; *) echo "the app is not in the program" >&2; exit 1 ;; esac

name=stayput-$version-$target
out=$PWD/target/packages
rm -rf "$out/$name" && mkdir -p "$out/$name"
cp "$program" README.md SECURITY.md LICENSE-MIT LICENSE-APACHE "$out/$name/"
bun scripts/licences.ts >"$out/$name/THIRD-PARTY.txt"
cd "$out"
case "$target" in
  *windows*) file=$name.zip; rm -f "$file"; 7z a -bso0 "$file" "$name" ;;
  *) file=$name.tar.gz; COPYFILE_DISABLE=1 tar -czf "$file" "$name" ;;
esac
if command -v sha256sum >/dev/null; then sha256sum "$file" >"$file.sha256"; else shasum -a 256 "$file" >"$file.sha256"; fi
rm -rf "$name"
cat "$file.sha256"
