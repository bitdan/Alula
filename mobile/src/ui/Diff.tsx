import { useState } from 'react';
import { ScrollView, StyleSheet, Text, View } from 'react-native';

import { useStrings } from '../i18n/strings';
import { Button } from './Button';
import { MONOSPACE, useTheme } from './theme';

const COLLAPSED_LINES = 16;

/** A unified diff. Colour is not the only sign: every line keeps its + or -. */
export function Diff({ text }: { text: string }) {
  const theme = useTheme();
  const strings = useStrings();
  const [isExpanded, setIsExpanded] = useState(false);
  const lines = text.replace(/\n$/, '').split('\n');
  const shown = isExpanded ? lines : lines.slice(0, COLLAPSED_LINES);
  const colorOf = (line: string) => {
    if (line.startsWith('@@')) return theme.accent;
    return line.startsWith('+') ? theme.ok : line.startsWith('-') ? theme.danger : theme.text;
  };
  return (
    <View>
      <ScrollView horizontal style={{ backgroundColor: theme.codeBackground }} contentContainerStyle={styles.content}>
        <Text selectable selectionColor={theme.selection} style={styles.code}>
          {shown.map((line, index) => (
            <Text key={index} style={{ color: colorOf(line) }}>
              {index > 0 ? `\n${line}` : line}
            </Text>
          ))}
        </Text>
      </ScrollView>
      {lines.length > COLLAPSED_LINES && (
        <Button label={isExpanded ? strings.showLess : `${strings.showMore} (${lines.length})`} onPress={() => setIsExpanded(!isExpanded)} />
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  content: { padding: 10 },
  code: { fontFamily: MONOSPACE, fontSize: 13, lineHeight: 20 },
});
