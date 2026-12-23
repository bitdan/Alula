import { StyleSheet, TextInput } from 'react-native';

import { runsToText } from '../markdown/parse';
import { useTheme } from '../ui/theme';
import type { SelectableTextProps } from './SelectableText';
import { reportSelection } from './selectionStore';
import { StyledRuns } from './StyledRuns';

/**
 * On iOS <Text selectable> only offers to copy the whole text (React Native 0.88,
 * RCTParagraphComponentView). A read-only multiline TextInput is a UITextView, which has the
 * system's real selection handles and tells us the selected range. The price: links inside it do
 * not open on tap.
 */
export function SelectableText({ runs, style }: SelectableTextProps) {
  const theme = useTheme();
  return (
    <TextInput
      multiline
      readOnly
      scrollEnabled={false}
      selectionColor={theme.accent}
      onSelectionChange={({ nativeEvent: { selection } }) =>
        reportSelection(runsToText(runs).slice(selection.start, selection.end))
      }
      style={[styles.text, { color: theme.text }, style]}
    >
      <StyledRuns runs={runs} theme={theme} />
    </TextInput>
  );
}

const styles = StyleSheet.create({ text: { fontSize: 16, lineHeight: 25, padding: 0, paddingTop: 0 } });
