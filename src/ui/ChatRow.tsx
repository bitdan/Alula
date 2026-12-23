import * as Clipboard from 'expo-clipboard';
import { memo, useMemo } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';

import type { AssistantItem, ChatItem, ToolItem, UserItem } from '../data/types';
import { CodeBlock, MarkdownView, StreamingMarkdown } from '../markdown/MarkdownView';
import { parseMarkdown, segmentsToText, type Run } from '../markdown/parse';
import { SelectableText } from '../selection/SelectableText';
import { chatStore, useExpanded, useLiveText } from '../store/useChatStore';
import { Button } from './Button';
import { MONOSPACE, useTheme } from './theme';

type RowActions = { onQuote: (text: string) => void; onSelectAll: (text: string) => void };

export const ChatRow = memo(function ChatRow({ item, ...actions }: { item: ChatItem } & RowActions) {
  return (
    <View style={styles.row}>
      {item.kind === 'user' && <UserRow item={item} />}
      {item.kind === 'tool' && <ToolRow item={item} />}
      {item.kind === 'assistant' &&
        (item.status === 'streaming' ? <LiveRow id={item.id} /> : <AssistantRow item={item} {...actions} />)}
    </View>
  );
});

function UserRow({ item }: { item: UserItem }) {
  const theme = useTheme();
  const runs = useMemo<Run[]>(() => [{ text: item.text }], [item.text]);
  return (
    <View style={[styles.bubble, { backgroundColor: theme.bubble }]}>
      {item.quotes.map((quote, index) => (
        <Text key={index} numberOfLines={3} style={[styles.quote, { color: theme.muted, borderColor: theme.accent }]}>
          {quote}
        </Text>
      ))}
      {item.text !== '' && <SelectableText runs={runs} />}
    </View>
  );
}

function LiveRow({ id }: { id: string }) {
  return <StreamingMarkdown text={useLiveText(id)} />;
}

function AssistantRow({ item, onQuote, onSelectAll }: { item: AssistantItem } & RowActions) {
  const theme = useTheme();
  const plainText = () => segmentsToText(parseMarkdown(item.text));
  return (
    <View>
      <MarkdownView source={item.text} selectable />
      {item.status === 'stopped' && <Text style={[styles.note, { color: theme.muted }]}>已停止</Text>}
      <View style={styles.actions}>
        <Button label="复制" onPress={() => void Clipboard.setStringAsync(item.text).catch(() => undefined)} />
        <Button label="引用" onPress={() => onQuote(plainText())} />
        <Button label="选择文字" onPress={() => onSelectAll(plainText())} />
      </View>
    </View>
  );
}

const TOOL_STATUS = { running: '运行中', ok: '完成', error: '出错', stopped: '已停止' } as const;

function ToolRow({ item }: { item: ToolItem }) {
  const theme = useTheme();
  const expanded = useExpanded(item.id);
  const statusColor = item.status === 'error' ? theme.danger : item.status === 'ok' ? theme.ok : theme.muted;
  return (
    <View style={[styles.tool, { borderColor: theme.border, backgroundColor: theme.card }]}>
      <Pressable
        accessibilityRole="button"
        accessibilityState={{ expanded }}
        accessibilityLabel={`${item.name} ${item.title}`}
        onPress={() => chatStore.toggleExpanded(item.id)}
        style={styles.toolHeader}
      >
        <Text style={{ color: theme.muted }}>{expanded ? '▾' : '▸'}</Text>
        <Text style={[styles.toolName, { color: theme.text }]}>{item.name}</Text>
        <Text numberOfLines={1} style={[styles.toolTitle, { color: theme.muted }]}>
          {item.title}
        </Text>
        <Text style={[styles.toolStatus, { color: statusColor }]}>{TOOL_STATUS[item.status]}</Text>
      </Pressable>
      {expanded && (
        <View style={styles.toolBody}>
          <CodeBlock language="输出" text={item.output || '还没有输出'} selectable />
        </View>
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  row: { width: '100%', maxWidth: 820, alignSelf: 'center', paddingHorizontal: 16, paddingVertical: 8 },
  bubble: { alignSelf: 'flex-end', maxWidth: '88%', borderRadius: 16, paddingHorizontal: 14, paddingVertical: 10, gap: 8 },
  quote: { borderLeftWidth: 3, paddingLeft: 8, fontSize: 14, lineHeight: 20 },
  note: { fontSize: 13, marginTop: 8 },
  actions: { flexDirection: 'row', marginLeft: -10, marginTop: 4 },
  tool: { borderWidth: StyleSheet.hairlineWidth, borderRadius: 10 },
  toolHeader: { flexDirection: 'row', alignItems: 'center', gap: 8, minHeight: 44, paddingHorizontal: 12 },
  toolName: { fontWeight: '600', fontSize: 14 },
  toolTitle: { flex: 1, fontFamily: MONOSPACE, fontSize: 13 },
  toolStatus: { fontSize: 12 },
  toolBody: { paddingHorizontal: 8, paddingBottom: 8 },
});
