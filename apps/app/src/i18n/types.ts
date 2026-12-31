import type { en } from "./en.ts";

export type Plural = { one: string; few: string; other: string };
export type Key = keyof typeof en;
/** English decides which keys exist and which of them are plurals. */
export type Messages = { [K in Key]: (typeof en)[K] extends string ? string : Plural };
