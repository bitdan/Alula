import { LegendList, type LegendListRef, type LegendListRenderItemProps } from '@legendapp/list/react-native';
import * as Clipboard from 'expo-clipboard';
import { Copy, TextQuote, TextSelect } from 'lucide-react-native';
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { Alert, FlatList, ScrollView, StyleSheet, Text, View } from 'react-native';

import { useStrings } from '../i18n/strings';
import { parseMarkdown, segmentsToText } from '../markdown/parse';
import type { Entry } from '../protocol/types';
import { SelectableText } from '../selection/SelectableText';
import { clearSelection, noteOwnCopy, useSelectedText } from '../selection/selectionStore';
import { useSelectionSource } from '../selection/useSelectionSource';
import type { Computer, LocalSession } from '../sync/computer';
import { BottomSheet } from './BottomSheet';
import { Button } from './Button';
import { CardView } from './Cards';
import { EntryRow, OutgoingRow } from './ChatRow';
import { Group, GroupRow } from './Group';
import { anchors } from './kept';
import { buildRows, splitIntoChunks, type Row } from './model';
import { Sheet } from './Sheet';
import { useTheme } from './theme';
import { PreparingRow, WorkingRow } from './WorkingRow';
import { useComputer } from './useComputer';

type ConversationProps = {
  computer: Computer;
  sessionKey: string;
  session: LocalSession | undefined;
  onQuote: (text: string) => void;
};

/** Shows a placeholder until there is something to show, so the list can start in the right place. */
export function Conversation(props: ConversationProps) {
  const { computer, sessionKey, session } = props;
  const theme = useTheme();
  const strings = useStrings();
  const view = useComputer(computer, (state) => state.conversations.get(sessionKey));
  const isOnline = useComputer(computer, (state) => state.status === 'online');
  // A session out of the history is empty until its agent has read it back.
  const isReadingBack = isOnline && view?.conversation?.entries.length === 0 && session?.state === 'idle' && session.record !== null;
  if (view?.conversation && !isReadingBack) {
    return <EntryList {...props} entries={view.conversation.entries} more={view.conversation.more} isLoadingOlder={view.isLoadingOlder} />;
  }
  return (
    <View style={styles.placeholder}>
      <Text style={[styles.placeholderText, { color: theme.muted }]}>
        {view?.state === 'missing' ? strings.missing : isOnline ? strings.loading : strings.noCopy}
      </Text>
    </View>
  );
}

type EntryListProps = ConversationProps & { entries: readonly Entry[]; more: boolean; isLoadingOlder: boolean };

function EntryList({ computer, sessionKey, session, onQuote, entries, more, isLoadingOlder }: EntryListProps) {
  const theme = useTheme();
  const strings = useStrings();
  const list = useRef<LegendListRef>(null);
  const outbox = useComputer(computer, (state) => state.outbox);
  const upload = useComputer(computer, (state) => state.upload);
  const isOnline = useComputer(computer, (state) => state.status === 'online');
  const rows = useMemo(
    () => buildRows(entries, outbox.filter((message) => message.sessionKey === sessionKey), session),
    [entries, outbox, session, sessionKey],
  );
  const newestOutgoing = outbox.findLast((message) => message.sessionKey === sessionKey)?.id;
  const shownOutgoing = useRef(newestOutgoing);
  const [isFollowing, setIsFollowing] = useState(() => !anchors.has(sessionKey));
  const [initialPosition] = useState(() => {
    const anchor = anchors.get(sessionKey);
    const index = anchor ? rows.findIndex((row) => row.id === anchor.key) : -1;
    // The list reports how far the item is scrolled past the top, and takes the distance below it.
    return anchor && index >= 0 ? { index, viewOffset: -anchor.offset } : null;
  });
  const [sheet, setSheet] = useState<{ title: string; text: string } | null>(null);
  const [menu, setMenu] = useState<Entry | null>(null);
  const selectedText = useSelectedText();
  useSelectionSource();

  useEffect(() => list.current?.getState().listen('isFollowingEnd', setIsFollowing), []);
  useEffect(() => clearSelection, []);

  // Only once the row exists: scrolling when the button is pressed would end above it.
  useEffect(() => {
    if (newestOutgoing && newestOutgoing !== shownOutgoing.current) void list.current?.scrollToEnd({ animated: false });
    shownOutgoing.current = newestOutgoing;
  }, [newestOutgoing]);

  // Read once on leaving, while the list is still attached: this cleanup runs before its own.
  useLayoutEffect(() => {
    const current = list.current;
    return () => {
      const anchor = current?.anchorVisibleContent({ hold: false });
      if (!current || !anchor) return;
      if (current.getState().isFollowingEnd) anchors.delete(sessionKey);
      else anchors.set(sessionKey, anchor);
    };
  }, [sessionKey]);

  const quote = useCallback(
    (text: string) => {
      onQuote(text);
      clearSelection();
      setSheet(null);
    },
    [onQuote],
  );
  const showAll = useCallback(
    async (entry: Entry) => {
      const full = await computer.fetchEntry(sessionKey, entry.id);
      if (full) setSheet({ title: full.tool?.title || strings.showAll, text: full.tool?.detail || full.text });
      else Alert.alert(strings.loadFailed);
    },
    [computer, sessionKey, strings],
  );
  const renderItem = useCallback(
    ({ item }: LegendListRenderItemProps<Row>) => (
      <View style={styles.row}>
        {item.type === 'entry' && (
          <EntryRow
            sessionKey={sessionKey}
            entry={item.entry}
            isLive={item.isLive}
            onMenu={setMenu}
            onShowAll={showAll}
          />
        )}
        {item.type === 'outgoing' && (
          <OutgoingRow
            message={item.message}
            canSend={isOnline}
            progress={upload?.message === item.message.id ? upload.progress : null}
            onRetry={(id) => computer.retryMessage(id)}
            onDiscard={(id) => computer.discardMessage(id)}
          />
        )}
        {item.type === 'working' && <WorkingRow since={item.since} />}
        {item.type === 'preparing' && <PreparingRow />}
        {item.type === 'card' && <CardView key={item.id} computer={computer} sessionKey={sessionKey} card={item.card} />}
      </View>
    ),
    [computer, isOnline, sessionKey, showAll, upload],
  );
  const copy = (entry: Entry) => {
    setMenu(null);
    noteOwnCopy(entry.text);
    Clipboard.setStringAsync(entry.text).catch(() => Alert.alert(strings.copyFailed));
  };
  const loadOlder = () => void computer.loadOlder(sessionKey);
  const pill = [styles.pill, { backgroundColor: theme.background, borderColor: theme.border }];
  const hasCards = (session?.cards.length ?? 0) > 0;

  return (
    <View testID="conversation" style={styles.container}>
      <LegendList
        ref={list}
        data={rows}
        keyExtractor={(row) => row.id}
        getItemType={(row) => (row.type === 'entry' ? row.entry.kind : row.type)}
        renderItem={renderItem}
        ListHeaderComponent={
          more ? (
            <View style={styles.older}>
              <Button label={isLoadingOlder ? strings.loadingOlder : strings.older} disabled={isLoadingOlder} onPress={loadOlder} />
            </View>
          ) : null
        }
        onStartReached={loadOlder}
        onStartReachedThreshold={1}
        estimatedItemSize={160}
        drawDistance={600}
        initialScrollAtEnd={initialPosition === null}
        initialScrollIndex={initialPosition ?? undefined}
        alignItemsAtEnd
        maintainScrollAtEnd={{ animated: false }}
        maintainScrollAtEndThreshold={0.05}
        maintainVisibleContentPosition
        recycleItems={false}
        keyboardDismissMode="interactive"
        keyboardShouldPersistTaps="handled"
        contentContainerStyle={styles.content}
      />
      <View pointerEvents="box-none" style={styles.floating}>
        {selectedText !== '' && sheet === null && (
          <View style={pill}>
            <Button label={strings.quoteSelection} onPress={() => quote(selectedText)} />
            <Button label="✕" accessibilityLabel={strings.cancel} onPress={clearSelection} />
          </View>
        )}
        {!isFollowing && (
          <View style={[pill, hasCards && { borderColor: theme.accent }]}>
            <Button
              label={`↓ ${hasCards ? strings.waitingForYou : strings.latest}`}
              onPress={() => void list.current?.scrollToEnd({ animated: false })}
            />
          </View>
        )}
      </View>
      {menu && (
        <BottomSheet title={strings.message} onClose={() => setMenu(null)} closeLabel={strings.close}>
          <ScrollView contentContainerStyle={styles.menu}>
            <Group>
              <GroupRow icon={Copy} label={strings.copy} onPress={() => copy(menu)} />
              <GroupRow
                icon={TextQuote}
                label={strings.quote}
                onPress={() => {
                  setMenu(null);
                  quote(plainTextOf(menu));
                }}
              />
              <GroupRow
                icon={TextSelect}
                label={strings.selectText}
                onPress={() => {
                  setMenu(null);
                  setSheet({ title: strings.selectText, text: plainTextOf(menu) });
                }}
              />
            </Group>
          </ScrollView>
        </BottomSheet>
      )}
      {sheet && (
        <Sheet
          title={sheet.title}
          actions={selectedText !== '' && <Button label={strings.quote} onPress={() => quote(selectedText)} />}
          onClose={() => setSheet(null)}
        >
          <FlatList
            data={splitIntoChunks(sheet.text)}
            keyExtractor={(_, index) => String(index)}
            renderItem={({ item }) => <SelectableText runs={[{ text: item }]} />}
            contentContainerStyle={styles.sheetContent}
          />
        </Sheet>
      )}
    </View>
  );
}

/** What the user wrote is not Markdown to be read, but text. */
function plainTextOf(entry: Entry): string {
  return entry.kind === 'user' ? entry.text : segmentsToText(parseMarkdown(entry.text));
}

const styles = StyleSheet.create({
  container: { flex: 1 },
  content: { paddingVertical: 12 },
  row: { width: '100%', maxWidth: 820, alignSelf: 'center', paddingHorizontal: 16, paddingVertical: 8 },
  older: { alignItems: 'center', padding: 8 },
  placeholder: { flex: 1, alignItems: 'center', justifyContent: 'center', padding: 24 },
  placeholderText: { fontSize: 15, textAlign: 'center' },
  floating: { position: 'absolute', left: 0, right: 0, bottom: 12, alignItems: 'center', gap: 8 },
  pill: {
    flexDirection: 'row',
    borderWidth: 1,
    borderRadius: 18,
    boxShadow: '0 2px 10px rgba(0, 0, 0, 0.18)',
  },
  sheetContent: { padding: 16 },
  menu: { paddingHorizontal: 16, paddingTop: 4, paddingBottom: 20 },
});
