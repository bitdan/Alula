import { memo } from 'react';
import { Linking, StyleSheet, Text, type TextStyle } from 'react-native';

import type { Run } from '../markdown/parse';
import { MONOSPACE, type Theme } from '../ui/theme';

const HEADING_SIZE = { 1: 22, 2: 19, 3: 17 } as const;

function styleFor(run: Run, theme: Theme): TextStyle {
  const style: { -readonly [Key in keyof TextStyle]: TextStyle[Key] } = {};
  if (run.gap) return styles.gap;
  if (run.bold) style.fontWeight = '600';
  if (run.italic) style.fontStyle = 'italic';
  if (run.strike) style.textDecorationLine = 'line-through';
  if (run.quote) style.color = theme.muted;
  if (run.heading) {
    style.fontSize = HEADING_SIZE[run.heading];
    style.lineHeight = HEADING_SIZE[run.heading] + 9;
  }
  if (run.code) {
    style.fontFamily = MONOSPACE;
    style.fontSize = 14;
    style.backgroundColor = theme.inlineCodeBackground;
  }
  if (run.href) {
    style.color = theme.accent;
    style.textDecorationLine = 'underline';
  }
  return style;
}

type StyledRunsProps = { runs: readonly Run[]; theme: Theme };

/** Nested <Text> only, so the parent stays one native text. */
export const StyledRuns = memo(function StyledRuns({ runs, theme }: StyledRunsProps) {
  return runs.map((run, index) => {
    const href = run.href;
    const open = href && /^https?:\/\//.test(href) ? () => void Linking.openURL(href).catch(() => undefined) : undefined;
    return (
      <Text key={index} style={styleFor(run, theme)} onPress={open}>
        {run.text}
      </Text>
    );
  });
});

const styles = StyleSheet.create({ gap: { fontSize: 8, lineHeight: 10 } });
