#!/usr/bin/env python3
"""Puts the texts of replacements/<lang>.ftl over the same keys in crates/vatra-cli/locales."""
import os

HERE = os.path.dirname(os.path.abspath(__file__))
for lang in ["en", "sk", "cs"]:
    with open(os.path.join(HERE, "replacements", f"{lang}.ftl"), encoding="utf-8") as handle:
        new = {line.split(" = ")[0]: line for line in handle.read().splitlines() if line}
    path = os.path.join(HERE, "..", "..", "crates", "vatra-cli", "locales", f"{lang}.ftl")
    with open(path, encoding="utf-8") as handle:
        lines = handle.read().splitlines()
    missing = set(new) - {line.split(" = ")[0] for line in lines}
    if missing:
        raise SystemExit(f"{lang}: no such key: {missing}")
    with open(path, "w", encoding="utf-8") as handle:
        handle.write("\n".join(new.get(line.split(" = ")[0], line) for line in lines) + "\n")
    print(lang, len(new), "keys")
