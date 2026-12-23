import { randomBytes } from 'node:crypto';
import { networkInterfaces } from 'node:os';
import { WebSocketServer } from 'ws';

import { startDemo } from './demo';
import { FakeComputer } from './fakeComputer';

/**
 * A fake computer on a real port, to try the app without Alula. Keys are new on every start.
 * `FAKE_PORT` takes another port than the one Alula itself uses.
 * `--strict-origin` refuses connections with an Origin header, as the protocol asks for.
 */
const PORT = Number(process.env.FAKE_PORT ?? 27866);
const isStrict = process.argv.includes('--strict-origin');
const fake = new FakeComputer((length) => Uint8Array.from(randomBytes(length)));
startDemo(fake);

const server = new WebSocketServer({
  port: PORT,
  path: '/v1',
  maxPayload: 65535,
  perMessageDeflate: false,
  verifyClient: ({ origin }: { origin: string | undefined }) => {
    const isAccepted = !fake.isPaused && !(isStrict && origin !== undefined);
    console.log(`Connection, Origin: ${origin ?? 'none'}${isAccepted ? '' : ', refused'}`);
    return isAccepted;
  },
});
server.on('connection', (socket) => {
  const connection = fake.accept(
    (data) => socket.send(data),
    () => socket.close(),
  );
  socket.on('message', (data, isBinary) => {
    if (isBinary) connection.data(Uint8Array.from(data as Buffer));
    else socket.close();
  });
  socket.on('close', connection.closed);
  socket.on('error', () => socket.close());
});

const addresses = Object.values(networkInterfaces())
  .flatMap((list) => list ?? [])
  .filter((item) => item.family === 'IPv4' && !item.internal)
  .map((item) => `${item.address}:${PORT}`);
console.log(`\n${fake.pairingLink([...addresses.slice(0, 7), `127.0.0.1:${PORT}`])}\n`);
