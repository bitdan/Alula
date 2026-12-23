import { LegendList, type LegendListRef, type LegendListRenderItemProps } from '@legendapp/list/react-native';
import { useCallback, useEffect, useLayoutEffect, useState, type RefObject } from 'react';
import { Modal, Platform, ScrollView, StyleSheet, Text, View } from 'react-native';
import { SafeAreaView } from 'react-native-safe-area-context';

import type { ChatItem } from '../data/types';
import { SelectableText } from '../selection/SelectableText';
import { clearSelection, useSelectedText } from '../selection/selectionStore';
import { useSelectionSource } from '../selection/useSelectionSource';
import { chatStore, useSession } from '../store/useChatStore';
import { Button } from './Button';
import { ChatRow } from './ChatRow';
import { useTheme } from './theme';

/** Mount with `key={sessionId}`: a session's list starts where the reader left it. */
export function Conversation({ sessionId, list }: { sessionId: string; list: RefObject<LegendListRef | null> }) {
  const theme = useTheme();
  const session = useSession(sessionId);
  const [isFollowing, setIsFollowing] = useState(() => chatStore.getAnchor(sessionId) === null);
  const [initialPosition] = useState(() => {
    const anchor = chatStore.getAnchor(sessionId);
    const index = anchor ? session.items.findIndex((item) => item.id === anchor.key) : -1;
    // The list reports how far the item is scrolled past the top, and takes the distance below it.
    return anchor && index >= 0 ? { index, viewOffset: -anchor.offset } : null;
  });
  const [textToSelect, setTextToSelect] = useState<string | null>(null);
  const selectedText = useSelectedText();
  useSelectionSource();

  useEffect(() => list.current?.getState().listen('isFollowingEnd', setIsFollowing), [list]);
  useEffect(() => clearSelection, []);

  // Read once on leaving, while the list is still attached: this cleanup runs before its own.
  useLayoutEffect(() => {
    const current = list.current;
    return () => {
      const anchor = current?.anchorVisibleContent({ hold: false });
      if (current && anchor) chatStore.setAnchor(sessionId, current.getState().isFollowingEnd ? null : anchor);
    };
  }, [list, sessionId]);

  const quote = useCallback(
    (text: string) => {
      chatStore.addQuote(sessionId, text);
      clearSelection();
      setTextToSelect(null);
    },
    [sessionId],
  );
  const renderItem = useCallback(
    ({ item }: LegendListRenderItemProps<ChatItem>) => <ChatRow item={item} onQuote={quote} onSelectAll={setTextToSelect} />,
    [quote],
  );

  return (
    <View testID="conversation" style={styles.container}>
      <LegendList
        ref={list}
        data={session.items}
        keyExtractor={(item) => item.id}
        getItemType={(item) => item.kind}
        renderItem={renderItem}
        estimatedItemSize={160}
        drawDistance={600}
        initialScrollAtEnd={initialPosition === null}
        initialScrollIndex={initialPosition ?? undefined}
        alignItemsAtEnd
        maintainScrollAtEnd={{ animated: false }}
        maintainScrollAtEndThreshold={0.05}
        maintainVisibleContentPosition
        recycleItems={false}
        {...nativeListProps}
        contentContainerStyle={styles.content}
      />
      <View pointerEvents="box-none" style={styles.floating}>
        {selectedText !== '' && textToSelect === null && (
          <View style={[styles.pill, { backgroundColor: theme.background, borderColor: theme.border }]}>
            <Button label="引用这段文字" onPress={() => quote(selectedText)} />
            <Button label="✕" accessibilityLabel="不引用" onPress={clearSelection} />
          </View>
        )}
        {!isFollowing && (
          <View style={[styles.pill, { backgroundColor: theme.background, borderColor: theme.border }]}>
            <Button label="↓ 回到最新" onPress={() => void list.current?.scrollToEnd({ animated: false })} />
          </View>
        )}
      </View>
      <Modal animationType="slide" visible={textToSelect !== null} onRequestClose={() => setTextToSelect(null)}>
        <SafeAreaView style={[styles.container, { backgroundColor: theme.background }]}>
          <View style={[styles.sheetHeader, { borderColor: theme.border }]}>
            <Text style={[styles.sheetTitle, { color: theme.text }]}>选择文字</Text>
            {selectedText !== '' && <Button label="引用选中" onPress={() => quote(selectedText)} />}
            <Button label="关闭" onPress={() => setTextToSelect(null)} />
          </View>
          <ScrollView contentContainerStyle={styles.sheetContent}>
            <SelectableText runs={[{ text: textToSelect ?? '' }]} />
          </ScrollView>
        </SafeAreaView>
      </Modal>
    </View>
  );
}

// The list renders plain DOM on the web, where these would end up as unknown attributes.
const nativeListProps =
  Platform.OS === 'web' ? {} : ({ keyboardDismissMode: 'interactive', keyboardShouldPersistTaps: 'handled' } as const);

const styles = StyleSheet.create({
  container: { flex: 1 },
  content: { paddingVertical: 12 },
  floating: { position: 'absolute', left: 0, right: 0, bottom: 12, alignItems: 'center', gap: 8 },
  pill: {
    flexDirection: 'row',
    borderWidth: StyleSheet.hairlineWidth,
    borderRadius: 18,
    boxShadow: '0 2px 10px rgba(0, 0, 0, 0.18)',
  },
  sheetHeader: { flexDirection: 'row', alignItems: 'center', borderBottomWidth: StyleSheet.hairlineWidth, padding: 12 },
  sheetTitle: { flex: 1, fontSize: 17, fontWeight: '600' },
  sheetContent: { padding: 16 },
});
