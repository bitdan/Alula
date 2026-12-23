import { describe, expect, it } from 'vitest';

import { makeReply } from '../tools/fakeComputer/replies';
import { createRandom } from '../tools/fakeComputer/random';
import { parseMarkdown, segmentsToText } from '../src/markdown/parse';
import { StreamingSplitter } from '../src/markdown/streaming';

describe('parseMarkdown', () => {
  it('keeps prose in one segment so a selection can cross blocks', () => {
    const segments = parseMarkdown('## 标题\n\n第一段 **重点**\n\n- 甲\n- 乙\n\n> 引用');
    expect(segments).toHaveLength(1);
    expect(segmentsToText(segments)).toBe('标题\n\n第一段 重点\n\n• 甲\n• 乙\n\n引用');
  });

  it('splits only at top-level code', () => {
    const segments = parseMarkdown('前\n\n```ts\nconst a = 1;\n```\n\n后');
    expect(segments.map((segment) => segment.type)).toEqual(['prose', 'code', 'prose']);
    expect(segments[1]).toEqual({ type: 'code', language: 'ts', text: 'const a = 1;' });
  });

  it('carries inline styles, links and literal characters', () => {
    const [segment] = parseMarkdown('a `<b>` & [文档](https://example.com) ~~旧~~');
    if (segment?.type !== 'prose') throw new Error('expected prose');
    expect(segment.runs).toContainEqual({ code: true, text: '<b>' });
    expect(segment.runs).toContainEqual({ href: 'https://example.com', text: '文档' });
    expect(segment.runs).toContainEqual({ strike: true, text: '旧' });
    expect(segmentsToText([segment])).toContain(' & ');
  });

  it('numbers, nests and ticks list items', () => {
    expect(segmentsToText(parseMarkdown('3. a\n4. b\n   - c'))).toBe('3. a\n4. b\n    ◦ c');
    expect(segmentsToText(parseMarkdown('- [x] 好\n- [ ] 没好'))).toBe('☑ 好\n☐ 没好');
  });

  it('survives every prefix of a reply', () => {
    const source = makeReply(createRandom(7), 12);
    for (let end = 0; end <= source.length; end += 3) expect(() => parseMarkdown(source.slice(0, end))).not.toThrow();
  });
});

describe('StreamingSplitter', () => {
  const reply = makeReply(createRandom(9), 40);

  it('loses nothing and never changes a part that is no longer last', () => {
    const splitter = new StreamingSplitter();
    let previous: readonly string[] = [];
    for (let end = 1; end <= reply.length; end += 5) {
      const text = reply.slice(0, end);
      const { parts, tail } = splitter.update(text);
      expect(parts.join('') + tail).toBe(text);
      previous.slice(0, -1).forEach((part, index) => expect(parts[index]).toBe(part));
      previous = parts;
    }
    expect(previous.length).toBeGreaterThan(3);
  });

  it('reads the same in parts as in one piece', () => {
    const { parts, tail } = new StreamingSplitter().update(reply);
    const joined = [...parts, tail].map((part) => segmentsToText(parseMarkdown(part))).filter(Boolean).join('\n\n');
    expect(joined).toBe(segmentsToText(parseMarkdown(reply)));
  });

  it('does not cut inside a code fence or a loose list', () => {
    expect(new StreamingSplitter().update('```\na\n\nbbbbb\n').parts).toEqual([]);
    expect(new StreamingSplitter().update('- a\n\n- bbbbb').parts).toEqual([]);
    expect(new StreamingSplitter().update('para\n\nnext paragraph').parts).toEqual(['para\n\n']);
  });

  it('starts over when the text was replaced', () => {
    const splitter = new StreamingSplitter();
    splitter.update('one\n\ntwo\n\nthree more');
    const { parts, tail } = splitter.update('else');
    expect([...parts, tail].join('')).toBe('else');
  });
});
