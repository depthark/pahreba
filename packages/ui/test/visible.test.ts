import { expect, test } from "bun:test";
import { oneLine, visible } from "../src/visible.ts";

test("direction, control and invisible characters are written out", () => {
  expect(visible("invoice\u202Efdp.exe")).toBe("invoice⟨U+202E⟩fdp.exe");
  expect(visible("a\u001b[2Jb\rc\u200bd\u{e0041}")).toBe("a⟨U+001B⟩[2Jb⟨U+000D⟩c⟨U+200B⟩d⟨U+E0041⟩");
  expect(visible("two\nlines\tand čeština")).toBe("two\nlines\tand čeština");
  expect(oneLine("rm -rf .\n# harmless")).toBe("rm -rf .⏎# harmless");
});

test("characters that are drawn as nothing or as an empty cell are written out", () => {
  for (const code of [0x2800, 0xfff0, 0x1bca0, 0x1d173, 0xe0080, 0xe0fff]) {
    expect(visible(String.fromCodePoint(code))).toBe(`⟨U+${code.toString(16).toUpperCase()}⟩`);
  }
});
