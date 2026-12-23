import { defineConfig } from 'vitest/config';

// Only plain TypeScript is tested here; nothing in tests/ may import react-native.
export default defineConfig({ test: { include: ['tests/**/*.test.ts'], environment: 'node' } });
