import type { ConfigContext, ExpoConfig } from 'expo/config';

// The development build has its own name and package, so it installs next to the released app.
export default ({ config }: ConfigContext): ExpoConfig => {
  const app = config as ExpoConfig;
  if (process.env.APP_VARIANT !== 'dev') return app;
  return { ...app, name: 'Alula Dev', android: { ...app.android, package: 'io.github.bitdan.alula.dev' } };
};
