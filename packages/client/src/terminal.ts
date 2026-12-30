/** What a terminal view has to draw. */
export type TerminalChunk = { screen: { cols: number; rows: number } | null; bytes: Uint8Array };

// Enough for a long scrollback; the session sends the whole screen again after a reconnect anyway.
const LIMIT = 2_000_000;

export function fromBase64(data: string): Uint8Array {
  return Uint8Array.from(atob(data), (c) => c.charCodeAt(0));
}

export function toBase64(text: string): string {
  return btoa(Array.from(new TextEncoder().encode(text), (byte) => String.fromCharCode(byte)).join(""));
}

/** Keeps recent output so that a view opened later can draw it. */
export class TerminalFeed {
  private chunks: TerminalChunk[] = [];
  private size = 0;
  private readonly listeners = new Set<(chunk: TerminalChunk) => void>();

  push(chunk: TerminalChunk): void {
    if (chunk.screen) {
      this.chunks = [];
      this.size = 0;
    }
    this.chunks.push(chunk);
    this.size += chunk.bytes.length;
    while (this.size > LIMIT && this.chunks.length > 1) this.size -= this.chunks.shift()?.bytes.length ?? 0;
    for (const listener of this.listeners) listener(chunk);
  }

  subscribe(listener: (chunk: TerminalChunk) => void): () => void {
    for (const chunk of this.chunks) listener(chunk);
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }
}
