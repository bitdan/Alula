import { memo, useState } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';

import { ImageStrip } from '../composer/ImageStrip';
import { useStrings } from '../i18n/strings';
import { CodeBlock, MarkdownView, StreamingMarkdown } from '../markdown/MarkdownView';
import type { Entry, ToolDetail } from '../protocol/types';
import type { OutgoingMessage } from '../sync/outbox';
import { Button } from './Button';
import { Diff } from './Diff';
import { useKept } from './kept';
import { formatCount } from './model';
import { MONOSPACE, useTheme } from './theme';

export type EntryActions = {
  /** A long press on a question or an answer. */
  onMenu: (entry: Entry) => void;
  onShowAll: (entry: Entry) => Promise<void>;
};

/** Entry ids are only unique within one session. */
type EntryRowProps = EntryActions & { sessionKey: string; entry: Entry; isLive: boolean };

export const EntryRow = memo(function EntryRow({ sessionKey, entry, isLive, ...actions }: EntryRowProps) {
  const theme = useTheme();
  return (
    <>
      {entry.kind === 'user' && <Bubble text={entry.text} onLongPress={() => actions.onMenu(entry)} />}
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

function Bubble({ text, onLongPress }: { text: string; onLongPress?: () => void }) {
  const theme = useTheme();
  return (
    <Pressable
      disabled={!onLongPress}
      onLongPress={onLongPress}
      style={({ pressed }) => [styles.bubble, { backgroundColor: theme.bubble, opacity: pressed ? 0.7 : 1 }]}
    >
      <Text style={[styles.message, { color: theme.text }]}>{text}</Text>
    </Pressable>
  );
}

function AnswerEntry({ entry, isLive, onMenu }: EntryRowProps) {
  const strings = useStrings();
  const theme = useTheme();
  if (isLive) return <StreamingMarkdown text={entry.text} />;
  return (
    <Pressable accessibilityHint={strings.menuHint} onLongPress={() => onMenu(entry)} style={({ pressed }) => pressed && styles.pressed}>
      {entry.kind === 'plan' && <Text style={[styles.planTitle, { color: theme.muted }]}>{strings.cards.plan}</Text>}
      <MarkdownView source={entry.text} selectable={false} />
    </Pressable>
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

/** `progress` of its images, while they are on their way. */
type OutgoingRowProps = { message: OutgoingMessage; canSend: boolean; progress: number | null; onRetry: (id: string) => void; onDiscard: (id: string) => void };

/** A message of this device that the conversation does not show yet. */
export function OutgoingRow({ message, canSend, progress, onRetry, onDiscard }: OutgoingRowProps) {
  const theme = useTheme();
  const strings = useStrings();
  const needsUser = message.state === 'failed' || message.state === 'unsure';
  // Pictures may take long enough to change one's mind.
  const canCancel = message.state === 'waiting' && (message.images?.length ?? 0) > 0;
  const status = message.state === 'waiting' && !canSend ? strings.sentOnceOnline : progress !== null ? strings.sendingImages(Math.round(progress * 100)) : strings.messageStates[message.state];
  const why = message.state === 'unsure' ? strings.unsureHint : message.failure ? strings.errors[message.failure] : '';
  return (
    <View style={styles.outgoing}>
      {message.images && <ImageStrip images={message.images} />}
      <Bubble text={message.text} />
      <Text accessibilityLiveRegion="polite" style={[styles.small, { color: needsUser ? theme.danger : theme.muted }]}>
        {status}
        {why && ` · ${why}`}
      </Text>
      {needsUser && (
        <View style={styles.actions}>
          <Button label={strings.resend} onPress={() => onRetry(message.id)} />
          <Button label={strings.delete} onPress={() => onDiscard(message.id)} />
        </View>
      )}
      {canCancel && <Button label={strings.cancelSending} onPress={() => onDiscard(message.id)} />}
    </View>
  );
}

const styles = StyleSheet.create({
  bubble: { alignSelf: 'flex-end', maxWidth: '88%', borderRadius: 16, paddingHorizontal: 14, paddingVertical: 10 },
  message: { fontSize: 16, lineHeight: 25 },
  pressed: { opacity: 0.7 },
  outgoing: { alignItems: 'flex-end', gap: 4 },
  note: { fontSize: 14, lineHeight: 20 },
  planTitle: { fontSize: 13, fontWeight: '600', marginBottom: 4 },
  actions: { flexDirection: 'row' },
  small: { fontSize: 12 },
  summary: { marginTop: 4 },
  cut: { flexDirection: 'row', alignItems: 'center', gap: 4 },
  tool: { borderWidth: StyleSheet.hairlineWidth, borderRadius: 10 },
  toolHeader: { flexDirection: 'row', alignItems: 'center', gap: 8, minHeight: 44, paddingHorizontal: 12, paddingVertical: 8 },
  toolTitle: { flex: 1, fontFamily: MONOSPACE, fontSize: 13, lineHeight: 19 },
  toolState: { fontSize: 12, maxWidth: '40%' },
  toolBody: { paddingHorizontal: 8, paddingBottom: 8, gap: 4 },
});
