import type { EntriesUpdate, Entry, EntryAppend } from '../protocol/types';

/** This device's copy of the end of one conversation. Entries are in order of `at`. */
export type Conversation = { gen: string; rev: number; more: boolean; entries: readonly Entry[] };

/** The answer to `session.open`. `null` means the copy cannot take it: open again without one. */
export function applyOpened(current: Conversation | null, update: EntriesUpdate): Conversation | null {
  if (update.reset) return replaceWith(update);
  if (!current || current.gen !== update.gen) return null;
  return { ...current, rev: Math.max(current.rev, update.rev), entries: mergeEntries(current.entries, update.entries) };
}

/**
 * An `entries` event. `null` means something was missed: keep the copy as it is and open again
 * with its `gen` and `rev`. Nothing of the event is applied then, or the new `rev` would hide the
 * very change that was missed.
 */
export function applyUpdate(current: Conversation | null, update: EntriesUpdate): Conversation | null {
  if (update.reset) return replaceWith(update);
  if (!current || current.gen !== update.gen) return null;
  const entries = mergeEntries(current.entries, update.entries).slice();
  for (const append of update.append) {
    const index = findIndex(entries, append.id);
    const entry = entries[index];
    if (!entry || entry.rev >= append.rev) continue;
    if (entry.rev !== append.base) return null;
    entries[index] = appendTo(entry, append);
  }
  return { ...current, rev: Math.max(current.rev, update.rev), entries };
}

/** An older page. Ignored when the conversation was replaced while it was on its way. */
export function applyOlder(
  current: Conversation,
  gen: string,
  page: { entries: readonly Entry[]; more: boolean },
): Conversation {
  if (current.gen !== gen) return current;
  const known = new Set(current.entries.map((entry) => entry.id));
  const older = page.entries.filter((entry) => !known.has(entry.id));
  return { ...current, more: page.more, entries: [...older, ...current.entries].sort((left, right) => left.at - right.at) };
}

/** The newest entries, small enough to keep on the device. */
export function trimConversation(conversation: Conversation, count: number): Conversation {
  if (conversation.entries.length <= count) return conversation;
  return { ...conversation, more: true, entries: conversation.entries.slice(-count) };
}

function replaceWith(update: EntriesUpdate): Conversation {
  return { gen: update.gen, rev: update.rev, more: update.more, entries: update.entries };
}

function mergeEntries(current: readonly Entry[], incoming: readonly Entry[]): readonly Entry[] {
  if (incoming.length === 0) return current;
  const merged = current.slice();
  const earliest = current[0]?.at ?? -1;
  for (const entry of incoming) {
    const index = findIndex(merged, entry.id);
    const known = merged[index];
    if (known) {
      if (entry.rev >= known.rev) merged[index] = entry;
      continue;
    }
    // Older than everything here: it belongs to a page that was not loaded yet.
    if (entry.at < earliest) continue;
    let position = merged.length;
    while (position > 0 && (merged[position - 1]?.at ?? -1) > entry.at) position -= 1;
    merged.splice(position, 0, entry);
  }
  return merged;
}

/** From the end, because changes nearly always hit the newest entries. */
function findIndex(entries: readonly Entry[], id: string): number {
  return entries.findLastIndex((entry) => entry.id === id);
}

function appendTo(entry: Entry, append: EntryAppend): Entry {
  return {
    ...entry,
    rev: append.rev,
    text: entry.text + append.text,
    cut: append.cut,
    tool: entry.tool && { ...entry.tool, detail: entry.tool.detail + append.detail, cut: append.detailCut },
  };
}
