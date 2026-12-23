import { getRandomBytes, randomUUID } from 'expo-crypto';

import type { ConnectionTools, OpenSocket } from '../connection/channel';
import { after } from './timers';

const openSocket: OpenSocket = (url, events) => {
  const socket = new WebSocket(url);
  socket.binaryType = 'arraybuffer';
  socket.onopen = events.onOpen;
  socket.onmessage = ({ data }: { data: unknown }) => events.onData(data instanceof ArrayBuffer ? new Uint8Array(data) : null);
  // An error is always followed by a close.
  socket.onclose = events.onClose;
  return {
    send: (data) => {
      if (socket.readyState === WebSocket.OPEN) socket.send(data);
    },
    close: () => socket.close(),
  };
};

export const tools: ConnectionTools = { openSocket, randomBytes: getRandomBytes, createId: randomUUID, after };
