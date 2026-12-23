import * as Clipboard from 'expo-clipboard';
import { memo, useMemo, useState } from 'react';
import { Alert, Pressable, StyleSheet, Text, View } from 'react-native';

import { useStrings } from '../i18n/strings';
import { CodeBlock, MarkdownView, StreamingMarkdown } from '../markdown/MarkdownView';
import { parseMarkdown, segmentsToText, type Run } from '../markdown/parse';
import type { Entry, ToolDetail } from '../protocol/types';
import { SelectableText } from '../selection/SelectableText';
import type { OutgoingMessage } from '../sync/outbox';
import { Button } from './Button';
import { Diff } from './Diff';
import { useKept } from './kept';
import { formatCount } from './model';
import { MONOSPACE, useTheme } from './theme';

export type EntryActions = {
  onQuote: (text: string) => void;
  onSelectAll: (text: string) => void;
  onShowAll: (entry: Entry) => Promise<void>;
};

/** Entry ids are only unique within one session. */
type EntryRowProps = EntryActions & { sessionKey: string; entry: Entry; isLive: boolean };

export const EntryRow = memo(function EntryRow({ sessionKey, entry, isLive, ...actions }: EntryRowProps) {
  const theme = useTheme();
  return (
    <>
      {entry.kind === 'user' && <Bubble text={entry.text} />}
      {(entry.kind === 'agent' || entry.kind === 'plan') && <AnswerEntry sessionKey={sessionKey} entry={entry} isLive={isLive} {...actions} />}
      {entry.kind === 'tool' && entry.tool && <ToolEntry sessionKey={sessionKey} entry={entry} tool={entry.tool} onShowAll={actions.onShowAll} />}
      {(entry.kind === 'note' || entry.kind === 'error') && entry.text !== '' && (
        <Text selectable style={[styles.note, { color: entry.kind === 'error' ? theme.danger : theme.muted }]}>
          {entry.text}
        </Text>
      )}
      {entry.cut !== null && !isLive && <ShowAll entry={entry} onShowAll={actions.onShowAll} />}
      <TurnSummary entry={entry} />
    </>
  );
});

function Bubble({ text }: { text: string }) {
  const theme = useTheme();
  const runs = useMemo<Run[]>(() => [{ text }], [text]);
  return (
    <View style={[styles.bubble, { backgroundColor: theme.bubble }]}>
      <SelectableText runs={runs} />
    </View>
  );
}

function AnswerEntry({ entry, isLive, onQuote, onSelectAll }: EntryRowProps) {
  const strings = useStrings();
  const theme = useTheme();
  if (isLive) return <StreamingMarkdown text={entry.text} />;
  const plainText = () => segmentsToText(parseMarkdown(entry.text));
  const copy = () => void Clipboard.setStringAsync(entry.text).catch(() => Alert.alert(strings.copyFailed));
  return (
    <View>
      {entry.kind === 'plan' && <Text style={[styles.planTitle, { color: theme.muted }]}>{strings.cards.plan}</Text>}
      <MarkdownView source={entry.text} selectable />
      <View style={styles.actions}>
        <Button label={strings.copy} onPress={copy} />
        <Button label={strings.quote} onPress={() => onQuote(plainText())} />
        <Button label={strings.selectText} onPress={() => onSelectAll(plainText())} />
      </View>
    </View>
  );
}

type ToolEntryProps = Pick<EntryRowProps, 'sessionKey' | 'entry' | 'onShowAll'> & { tool: ToolDetail };

function ToolEntry({ sessionKey, entry, tool, onShowAll }: ToolEntryProps) {
  const theme = useTheme();
  const strings = useStrings();
  const [isExpanded, setIsExpanded] = useKept(`tool/${sessionKey}/${entry.id}`, false);
  const stateColor = { running: theme.muted, ok: theme.ok, failed: theme.danger }[tool.state];
  const title = tool.title || (tool.format === 'thinking' ? strings.thinking : '');
  return (
    <View style={[styles.tool, { borderColor: theme.border, backgroundColor: theme.card }]}>
      <Pressable
        accessibilityRole="button"
        accessibilityState={{ expanded: isExpanded }}
        accessibilityLabel={`${title} ${strings.toolStates[tool.state]}`}
        onPress={() => setIsExpanded(!isExpanded)}
        style={styles.toolHeader}
      >
        <Text style={{ color: theme.muted }}>{isExpanded ? '▾' : '▸'}</Text>
        <Text ellipsizeMode="middle" numberOfLines={isExpanded ? undefined : 1} style={[styles.toolTitle, { color: theme.text }]}>
          {title}
        </Text>
        <Text numberOfLines={1} style={[styles.toolState, { color: stateColor }]}>
          {tool.result || strings.toolStates[tool.state]}
        </Text>
      </Pressable>
      {isExpanded && (
        <View style={styles.toolBody}>
          {tool.format === 'diff' && tool.detail !== '' ? (
            <Diff text={tool.detail} />
          ) : (
            <CodeBlock
              language={tool.format === 'thinking' ? strings.thinking : strings.output}
              text={tool.detail || strings.noOutput}
              selectable={tool.state !== 'running'}
            />
          )}
          {tool.cut !== null && <ShowAll entry={entry} onShowAll={onShowAll} />}
        </View>
      )}
    </View>
  );
}

function ShowAll({ entry, onShowAll }: { entry: Entry; onShowAll: EntryActions['onShowAll'] }) {
  const theme = useTheme();
  const strings = useStrings();
  const [isLoading, setIsLoading] = useState(false);
  const load = async () => {
    setIsLoading(true);
    await onShowAll(entry);
    setIsLoading(false);
  };
  return (
    <View style={styles.cut}>
      <Text style={[styles.small, { color: theme.muted }]}>{strings.cut}</Text>
      <Button label={strings.showAll} disabled={isLoading} onPress={() => void load()} />
    </View>
  );
}

function TurnSummary({ entry }: { entry: Entry }) {
  const theme = useTheme();
  const strings = useStrings();
  if (entry.took === null && !entry.tokens) return null;
  const parts = [
    entry.took === null ? '' : strings.took(Math.round(entry.took / 1000)),
    entry.tokens ? strings.tokens(formatCount(entry.tokens.input), formatCount(entry.tokens.output)) : '',
  ];
  return <Text style={[styles.small, styles.summary, { color: theme.muted }]}>{parts.filter(Boolean).join(' · ')}</Text>;
}

type OutgoingRowProps = { message: OutgoingMessage; canSend: boolean; onRetry: (id: string) => void; onDiscard: (id: string) => void };

/** A message of this device that the conversation does not show yet. */
export function OutgoingRow({ message, canSend, onRetry, onDiscard }: OutgoingRowProps) {
  const theme = useTheme();
  const strings = useStrings();
  const needsUser = message.state === 'failed' || message.state === 'unsure';
  const why = message.state === 'unsure' ? strings.unsureHint : message.failure ? strings.errors[message.failure] : '';
  return (
    <View style={styles.outgoing}>
      <Bubble text={message.text} />
      <Text accessibilityLiveRegion="polite" style={[styles.small, { color: needsUser ? theme.danger : theme.muted }]}>
        {message.state === 'waiting' && !canSend ? strings.sentOnceOnline : strings.messageStates[message.state]}
        {why && ` · ${why}`}
      </Text>
      {needsUser && (
        <View style={styles.actions}>
          <Button label={strings.resend} onPress={() => onRetry(message.id)} />
          <Button label={strings.delete} onPress={() => onDiscard(message.id)} />
        </View>
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  bubble: { alignSelf: 'flex-end', maxWidth: '88%', borderRadius: 16, paddingHorizontal: 14, paddingVertical: 10 },
  outgoing: { alignItems: 'flex-end', gap: 4 },
  note: { fontSize: 14, lineHeight: 20 },
  planTitle: { fontSize: 13, fontWeight: '600', marginBottom: 4 },
  actions: { flexDirection: 'row', marginLeft: -10, marginTop: 4 },
  small: { fontSize: 12 },
  summary: { marginTop: 4 },
  cut: { flexDirection: 'row', alignItems: 'center', gap: 4 },
  tool: { borderWidth: StyleSheet.hairlineWidth, borderRadius: 10 },
  toolHeader: { flexDirection: 'row', alignItems: 'center', gap: 8, minHeight: 44, paddingHorizontal: 12, paddingVertical: 8 },
  toolTitle: { flex: 1, fontFamily: MONOSPACE, fontSize: 13, lineHeight: 19 },
  toolState: { fontSize: 12, maxWidth: '40%' },
  toolBody: { paddingHorizontal: 8, paddingBottom: 8, gap: 4 },
});
