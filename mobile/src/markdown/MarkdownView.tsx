import * as Clipboard from 'expo-clipboard';
import { memo, useMemo, useState } from 'react';
import { ScrollView, StyleSheet, Text, View } from 'react-native';

import { useStrings } from '../i18n/strings';
import { SelectableText } from '../selection/SelectableText';
import { StyledRuns } from '../selection/StyledRuns';
import { Button } from '../ui/Button';
import { MONOSPACE, useTheme } from '../ui/theme';
import { parseMarkdown, type Run, type Segment } from './parse';
import { StreamingSplitter } from './streaming';

/** `selectable` is off while text grows: native selection restarts whenever its text changes. */
export const MarkdownView = memo(function MarkdownView({ source, selectable }: { source: string; selectable: boolean }) {
  const segments = useMemo(() => parseMarkdown(source), [source]);
  if (segments.length === 0) return null;
  return (
    <View style={styles.blocks}>
      {segments.map((segment, index) => (
        <SegmentView key={index} segment={segment} selectable={selectable} />
      ))}
    </View>
  );
});

export function StreamingMarkdown({ text }: { text: string }) {
  const theme = useTheme();
  const [splitter] = useState(() => new StreamingSplitter());
  const { parts, tail } = splitter.update(text);
  return (
    <View style={styles.blocks}>
      {parts.map((part, index) => (
        <MarkdownView key={index} source={part} selectable={false} />
      ))}
      <MarkdownView key="tail" source={tail} selectable={false} />
      <Text style={{ color: theme.accent }}>●</Text>
    </View>
  );
}

function SegmentView({ segment, selectable }: { segment: Segment; selectable: boolean }) {
  const theme = useTheme();
  if (segment.type === 'code') return <CodeBlock language={segment.language} text={segment.text} selectable={selectable} />;
  if (selectable) return <SelectableText runs={segment.runs} />;
  return (
    <Text style={[styles.prose, { color: theme.text }]}>
      <StyledRuns runs={segment.runs} theme={theme} />
    </Text>
  );
}

type CodeBlockProps = { language: string; text: string; selectable: boolean };

export function CodeBlock({ language, text, selectable }: CodeBlockProps) {
  const theme = useTheme();
  const strings = useStrings();
  const [copied, setCopied] = useState(false);
  const runs = useMemo<Run[]>(() => [{ text }], [text]);
  const copy = () => {
    Clipboard.setStringAsync(text).then(() => {
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    }, () => undefined);
  };
  return (
    <View style={[styles.code, { backgroundColor: theme.codeBackground, borderColor: theme.border }]}>
      <View style={styles.codeHeader}>
        <Text style={[styles.language, { color: theme.muted }]}>{language || 'text'}</Text>
        <Button label={copied ? strings.copied : strings.copy} onPress={copy} />
      </View>
      <ScrollView horizontal contentContainerStyle={styles.codeContent}>
        {selectable ? (
          <SelectableText runs={runs} style={styles.codeText} />
        ) : (
          <Text style={[styles.codeText, { color: theme.text }]}>{text}</Text>
        )}
      </ScrollView>
    </View>
  );
}

const styles = StyleSheet.create({
  blocks: { gap: 12 },
  prose: { fontSize: 16, lineHeight: 25 },
  code: { borderWidth: StyleSheet.hairlineWidth, borderRadius: 10, overflow: 'hidden' },
  codeHeader: { flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', paddingLeft: 12 },
  codeContent: { paddingHorizontal: 12, paddingBottom: 12 },
  codeText: { fontFamily: MONOSPACE, fontSize: 13, lineHeight: 20 },
  language: { fontSize: 12 },
});
