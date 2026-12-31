import { expect, test } from "bun:test";
import { oneLine, visible } from "../src/visible.ts";

test("direction, control and invisible characters are written out", () => {
  expect(visible("invoice\u202Efdp.exe")).toBe("invoice⟨U+202E⟩fdp.exe");
  expect(visible("a\u001b[2Jb\rc\u200bd\u{e0041}")).toBe("a⟨U+001B⟩[2Jb⟨U+000D⟩c⟨U+200B⟩d⟨U+E0041⟩");
  expect(visible("two\nlines\tand čeština")).toBe("two\nlines\tand čeština");
  expect(oneLine("rm -rf .\n# harmless")).toBe("rm -rf .⏎# harmless");
});
