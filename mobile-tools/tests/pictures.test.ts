import { describe, expect, it } from 'vitest';

import { FakeComputer } from '../fakeComputer/fakeComputer';
import { drawPicture, type FakeImage } from '../fakeComputer/pictures';
import { sumOf } from '../fakeComputer/transfers';
import { Phone, random } from './phone';

const have = (count: number) => {
  const segment = new Uint8Array(9);
  segment[0] = 3;
  new DataView(segment.buffer).setBigUint64(1, BigInt(count));
  return segment;
};

function setUp(images: (fake: FakeComputer) => FakeImage[]) {
  const fake = new FakeComputer(random);
  const phone = new Phone(fake);
  phone.start();
  const session = fake.addSession({ id: 's' });
  const entry = fake.addEntry(session, { kind: 'user', text: '看', images: images(fake) });
  const files = new Phone(fake, phone.keys, true);
  const get = (image: string, size = 'thumb', change: object = {}) => files.ask('media.get', { session: 's', gen: session.gen, entry: entry.id, image, size, ...change });
  const content = () => Buffer.concat(files.segments.splice(0).map((segment) => segment.content));
  return { fake, phone, session, entry, files, get, content };
}

describe('pictures of a conversation', () => {
  it('sends the small one and the whole one', () => {
    const { entry, get, content } = setUp((fake) => [fake.pictures.draw(1000, 600, 10)]);
    const [listed] = entry.images ?? [];
    const id = listed?.image ?? '';
    expect(listed).toMatchObject({ width: 1000, height: 600 });
    const small = get(id);
    expect(small.data).toMatchObject({ type: 'image/png' });
    expect(content().length).toBe(small.data?.bytes);
    expect(get(id, 'full').data?.bytes).toBe(listed?.bytes);
    expect(sumOf(content())).toBe(id);
  });

  it('only gives what the entry lists', () => {
    const { fake, get, content } = setUp((computer) => [computer.pictures.draw(10, 10, 10)]);
    const other = fake.pictures.draw(20, 20, 20).image ?? '';
    const own = sumOf(drawPicture(10, 10, 10));
    expect(get(other).error?.code).toBe('not_found');
    expect(get('C:/Windows/win.ini').error?.code).toBe('not_found');
    expect(get(own, 'thumb', { gen: 'other' }).error?.code).toBe('not_found');
    expect(get(own, 'huge').error?.code).toBe('bad_request');
    expect(content().length).toBe(0);
    fake.pictures.lost = 'gone';
    expect(get(own).data).toEqual({ why: 'gone' });
  });

  it('waits until the app says that it has them', () => {
    const { fake, entry, files, get } = setUp(() => []);
    entry.images = [fake.pictures.take(random(9 * 1024 * 1024))];
    get(entry.images[0]?.image ?? '', 'full');
    const count = () => files.segments.reduce((sum, segment) => sum + segment.content.length, 0);
    const first = count();
    expect(first).toBeGreaterThanOrEqual(8 * 1024 * 1024);
    expect(first).toBeLessThan(9 * 1024 * 1024);
    files.send(have(first));
    expect(count()).toBe(9 * 1024 * 1024);
  });

  it('keeps connections for pictures and files apart', () => {
    const { fake, phone, files, get } = setUp((computer) => [computer.pictures.draw(10, 10, 10)]);
    expect(get(sumOf(drawPicture(10, 10, 10))).ok).toBe(true);
    expect(files.ask('transfer.get', { item: 'x', at: 0 }).error?.code).toBe('bad_request');
    const other = new Phone(fake, phone.keys, true);
    other.ask('transfer.get', { item: 'x', at: 0 });
    expect(other.ask('media.get', { size: 'thumb' }).error?.code).toBe('bad_request');
  });

  it('lists what came with a message under the sum of its bytes', () => {
    const { phone, session } = setUp(() => []);
    // The start of a JPEG of 40 × 30.
    const photo = Uint8Array.from([0xff, 0xd8, 0xff, 0xc0, 0, 11, 8, 0, 30, 0, 40, 1, 1, 0x11, 0]);
    phone.ask('image.put', { image: 'a', size: photo.length, at: 0, data: Buffer.from(photo).toString('base64') });
    phone.ask('message.send', { session: 's', text: '看这个', when: 'queue', images: ['a'] });
    expect(session.entries.at(-1)).toMatchObject({ text: '看这个', images: [{ image: sumOf(photo), width: 40, height: 30, bytes: photo.length }] });
  });
});
