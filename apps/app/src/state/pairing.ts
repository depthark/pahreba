// A code works once and becomes a token of this device.

export const TOKEN = "stayput.token";

/** On the computer itself a token lives as long as the tab. A phone keeps it until it is removed. */
const here = ["localhost", "127.0.0.1", "[::1]"].includes(location.hostname);
export const store: Storage = here ? sessionStorage : localStorage;

/** The code from an address such as `/#pair=...`. It leaves the address and the history of the browser. */
export function codeInAddress(): string | null {
  const code = new URLSearchParams(location.hash.slice(1)).get("pair");
  if (code) history.replaceState(null, "", location.pathname);
  return code;
}

/** `null` when the code does not work. */
export async function pair(code: string): Promise<string | null> {
  try {
    const answer = await fetch("/pair", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ code: code.trim() }),
    });
    const token: unknown = answer.ok ? (await answer.json()).token : null;
    if (typeof token !== "string") return null;
    store.setItem(TOKEN, token);
    return token;
  } catch {
    return null;
  }
}
