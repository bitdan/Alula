import type { ConfigContext, ExpoConfig } from 'expo/config';

import { versionCodeOf } from './src/update/version.ts';

// The development build has its own name and package, so it installs next to the released app.
export default ({ config }: ConfigContext): ExpoConfig => {
  const base = config as ExpoConfig;
  const app = { ...base, android: { ...base.android, versionCode: versionCodeOf(base.version ?? '') } };
  if (process.env.APP_VARIANT !== 'dev') return app;
  return { ...app, name: 'Alula Dev', android: { ...app.android, package: 'io.github.bitdan.alula.dev' } };
};
