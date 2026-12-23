import { StyleSheet, Text, type StyleProp, type TextStyle } from 'react-native';

import type { Run } from '../markdown/parse';
import { useTheme } from '../ui/theme';
import { StyledRuns } from './StyledRuns';

export type SelectableTextProps = { runs: readonly Run[]; style?: StyleProp<TextStyle> };

/** Android and web: the platform's own selection works on one <Text>, nested styles included. */
export function SelectableText({ runs, style }: SelectableTextProps) {
  const theme = useTheme();
  return (
    <Text selectable selectionColor={theme.selection} style={[styles.text, { color: theme.text }, style]}>
      <StyledRuns runs={runs} theme={theme} />
    </Text>
  );
}

const styles = StyleSheet.create({ text: { fontSize: 16, lineHeight: 25 } });
