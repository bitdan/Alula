import { Platform, useColorScheme } from 'react-native';

const light = {
  background: '#ffffff',
  /** Behind cards that lie on `surface`. */
  grouped: '#f2f2f0',
  surface: '#ffffff',
  card: '#f5f5f4',
  bubble: '#e9eefb',
  border: '#dededb',
  text: '#1c1c1a',
  muted: '#6b6b66',
  accent: '#2f5fd0',
  onAccent: '#ffffff',
  /** The one main button of a screen. */
  primary: '#1c1c1a',
  onPrimary: '#ffffff',
  codeBackground: '#f0f0ee',
  /** See-through, because Android paints it over the selection highlight. */
  inlineCodeBackground: '#1c1c1a12',
  selected: '#e3e8f5',
  danger: '#b3261e',
  warning: '#a86500',
  ok: '#2b7a3f',
  selection: '#2f5fd055',
};

export type Theme = typeof light;

const dark: Theme = {
  background: '#161615',
  grouped: '#1a1a18',
  surface: '#282826',
  card: '#222220',
  bubble: '#26324d',
  border: '#373734',
  text: '#ececea',
  muted: '#a0a09a',
  accent: '#7ea2f5',
  onAccent: '#10182b',
  primary: '#ececea',
  onPrimary: '#161615',
  codeBackground: '#262624',
  inlineCodeBackground: '#ececea1a',
  selected: '#2b3347',
  danger: '#f2867e',
  warning: '#e5ae4a',
  ok: '#7ecb91',
  selection: '#7ea2f566',
};

export function useTheme(): Theme {
  return useColorScheme() === 'dark' ? dark : light;
}

export const MONOSPACE = Platform.select({ ios: 'Menlo', android: 'monospace', default: 'Menlo, Consolas, monospace' });
