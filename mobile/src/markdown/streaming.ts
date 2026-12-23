const PART_LIMIT = 1500;

/**
 * Splits growing Markdown into closed parts, which never change again, and an open tail.
 * Only the last part and the tail are parsed on a tick, so a tick costs the same however long the
 * reply gets. Parts are joined again once the reply is done, which is when text becomes selectable
 * across all of it.
 */
export class StreamingSplitter {
  private parts: readonly string[] = [];
  private closed = 0;
  private scanned = 0;
  private fence: string | null = null;
  private text = '';

  update(text: string): { parts: readonly string[]; tail: string } {
    if (!text.startsWith(this.text)) this.reset();
    this.text = text;
    let lineEnd = text.indexOf('\n', this.scanned);
    let boundary = this.closed;
    while (lineEnd !== -1) {
      const line = text.slice(this.scanned, lineEnd);
      const mark = /^\s{0,3}(`{3,}|~{3,})/.exec(line)?.[1];
      if (this.fence) {
        const isClosing = mark?.startsWith(this.fence) && line.trim() === mark;
        if (isClosing) this.fence = null;
      } else if (mark) {
        this.fence = mark;
      } else if (line.trim() === '') {
        // The next character decides: an indented line or another list item still belongs to the block above.
        const next = text.slice(lineEnd + 1, lineEnd + 5);
        if (next.length < 4) break;
        if (!/^(\s|[-*+] |\d+[.)])/.test(next)) boundary = lineEnd + 1;
      }
      this.scanned = lineEnd + 1;
      lineEnd = text.indexOf('\n', this.scanned);
    }
    if (boundary > this.closed) {
      this.append(text.slice(this.closed, boundary));
      this.closed = boundary;
    }
    return { parts: this.parts, tail: text.slice(this.closed) };
  }

  /** The text was replaced instead of continued. */
  private reset(): void {
    this.parts = [];
    this.closed = 0;
    this.scanned = 0;
    this.fence = null;
  }

  private append(block: string): void {
    const last = this.parts.at(-1);
    this.parts =
      last !== undefined && last.length < PART_LIMIT ? [...this.parts.slice(0, -1), last + block] : [...this.parts, block];
  }
}
