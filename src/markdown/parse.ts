import { marked, type Token, type Tokens } from 'marked';

export type RunStyle = {
  bold?: boolean;
  italic?: boolean;
  strike?: boolean;
  code?: boolean;
  quote?: boolean;
  heading?: 1 | 2 | 3;
  href?: string;
  /** The short empty line between two blocks. */
  gap?: boolean;
};

export type Run = RunStyle & { text: string };

/**
 * Consecutive prose blocks become ONE segment, so the platform draws them as one text and a
 * selection can cross paragraphs, headings and lists. Code needs its own sideways scrolling view,
 * so it ends the segment.
 */
export type Segment = { type: 'prose'; runs: Run[] } | { type: 'code'; language: string; text: string };

export function parseMarkdown(source: string): Segment[] {
  const segments: Segment[] = [];
  const proseRuns = (): Run[] => {
    const last = segments.at(-1);
    if (last?.type === 'prose') {
      last.runs.push({ text: '\n' }, { text: '\n', gap: true });
      return last.runs;
    }
    const runs: Run[] = [];
    segments.push({ type: 'prose', runs });
    return runs;
  };

  for (const token of marked.lexer(source)) {
    if (token.type === 'space' || token.type === 'def') continue;
    if (token.type === 'code') {
      const code = token as Tokens.Code;
      segments.push({ type: 'code', language: code.lang ?? '', text: code.text });
      continue;
    }
    addBlock(token, {}, proseRuns(), 0);
  }
  return segments;
}

export function runsToText(runs: readonly Run[]): string {
  return runs.map((run) => run.text).join('');
}

/** What "copy" and "quote" use for a whole message: readable text, code included, no Markdown marks. */
export function segmentsToText(segments: readonly Segment[]): string {
  return segments.map((segment) => (segment.type === 'code' ? segment.text : runsToText(segment.runs))).join('\n\n');
}

function addBlock(token: Token, style: RunStyle, runs: Run[], depth: number): void {
  switch (token.type) {
    case 'heading': {
      const heading = token as Tokens.Heading;
      addInline(heading.tokens, { ...style, bold: true, heading: Math.min(heading.depth, 3) as 1 | 2 | 3 }, runs);
      return;
    }
    case 'paragraph':
      addInline((token as Tokens.Paragraph).tokens, style, runs);
      return;
    case 'blockquote':
      addBlocks((token as Tokens.Blockquote).tokens, { ...style, quote: true }, runs, depth);
      return;
    case 'list':
      addList(token as Tokens.List, style, runs, depth);
      return;
    case 'table':
      addTable(token as Tokens.Table, style, runs);
      return;
    case 'hr':
      runs.push({ ...style, text: '———' });
      return;
    case 'code':
      // Only code nested in a list or quote gets here; it stays in the text so the item is not torn apart.
      runs.push({ ...style, code: true, text: (token as Tokens.Code).text });
      return;
    default:
      if ('tokens' in token && token.tokens) addInline(token.tokens, style, runs);
      else runs.push({ ...style, text: 'text' in token ? String(token.text) : token.raw });
  }
}

function addBlocks(tokens: readonly Token[], style: RunStyle, runs: Run[], depth: number): void {
  let first = true;
  for (const token of tokens) {
    if (token.type === 'space') continue;
    if (!first) runs.push({ text: '\n' });
    addBlock(token, style, runs, depth);
    first = false;
  }
}

function addList(list: Tokens.List, style: RunStyle, runs: Run[], depth: number): void {
  const start = typeof list.start === 'number' ? list.start : 1;
  list.items.forEach((item, index) => {
    if (index > 0) runs.push({ text: '\n' });
    const marker = item.task ? (item.checked ? '☑' : '☐') : list.ordered ? `${start + index}.` : depth > 0 ? '◦' : '•';
    runs.push({ ...style, text: `${'    '.repeat(depth)}${marker} ` });
    // marked repeats the checkbox as a token of its own; the marker already shows it.
    addBlocks(item.tokens.filter((token) => token.type !== 'checkbox'), style, runs, depth + 1);
  });
}

function addTable(table: Tokens.Table, style: RunStyle, runs: Run[]): void {
  const addRow = (cells: readonly Tokens.TableCell[], rowStyle: RunStyle) =>
    cells.forEach((cell, index) => {
      if (index > 0) runs.push({ ...rowStyle, text: '  │  ' });
      addInline(cell.tokens, rowStyle, runs);
    });
  addRow(table.header, { ...style, bold: true });
  for (const row of table.rows) {
    runs.push({ text: '\n' });
    addRow(row, style);
  }
}

function addInline(tokens: readonly Token[], style: RunStyle, runs: Run[]): void {
  for (const token of tokens) {
    switch (token.type) {
      case 'strong':
        addInline((token as Tokens.Strong).tokens, { ...style, bold: true }, runs);
        break;
      case 'em':
        addInline((token as Tokens.Em).tokens, { ...style, italic: true }, runs);
        break;
      case 'del':
        addInline((token as Tokens.Del).tokens, { ...style, strike: true }, runs);
        break;
      case 'codespan':
        runs.push({ ...style, code: true, text: (token as Tokens.Codespan).text });
        break;
      case 'link': {
        const link = token as Tokens.Link;
        addInline(link.tokens, { ...style, href: link.href }, runs);
        break;
      }
      case 'br':
        runs.push({ text: '\n' });
        break;
      case 'checkbox':
        break;
      default:
        if ('tokens' in token && token.tokens) addInline(token.tokens, style, runs);
        else runs.push({ ...style, text: 'text' in token ? String(token.text) : token.raw });
    }
  }
}
