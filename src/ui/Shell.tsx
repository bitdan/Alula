import type { LegendListRef } from '@legendapp/list/react-native';
import { useEffect, useRef, useState } from 'react';
import { BackHandler, StyleSheet, Text, useWindowDimensions, View } from 'react-native';
import { KeyboardAvoidingView } from 'react-native-keyboard-controller';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { Composer } from '../composer/Composer';
import { chatStore, useSession } from '../store/useChatStore';
import { Button } from './Button';
import { Conversation } from './Conversation';
import { layoutFor } from './layout';
import { SessionList } from './SessionList';
import { useTheme } from './theme';

/**
 * Both panes stay mounted in the same place of the tree at every width. In one-pane mode the list
 * covers the conversation instead of replacing it, so rotating or resizing loses nothing.
 */
export function Shell() {
  const theme = useTheme();
  const insets = useSafeAreaInsets();
  const { width } = useWindowDimensions();
  const { twoPane, sidebarWidth } = layoutFor(width);
  const [sessionId, setSessionId] = useState('long');
  const [listOpen, setListOpen] = useState(false);
  const session = useSession(sessionId);
  const list = useRef<LegendListRef>(null);
  const listCovers = !twoPane && listOpen;
  const chatOnly = !twoPane && !listOpen;

  useEffect(() => {
    if (!chatOnly) return;
    const subscription = BackHandler.addEventListener('hardwareBackPress', () => {
      setListOpen(true);
      return true;
    });
    return () => subscription.remove();
  }, [chatOnly]);

  const select = (id: string) => {
    setSessionId(id);
    setListOpen(false);
  };

  return (
    <View style={[styles.root, { backgroundColor: theme.background, paddingTop: insets.top }]}>
      <View
        style={[
          { backgroundColor: theme.sidebar, borderColor: theme.border, paddingLeft: insets.left, paddingBottom: insets.bottom },
          twoPane && [styles.sidebar, { width: sidebarWidth + insets.left }],
          listCovers && [styles.cover, { top: insets.top, paddingRight: insets.right }],
          chatOnly && styles.hidden,
        ]}
      >
        <SessionList selectedId={sessionId} onSelect={select} />
      </View>
      <KeyboardAvoidingView
        behavior="padding"
        keyboardVerticalOffset={-insets.bottom}
        accessibilityElementsHidden={listCovers}
        importantForAccessibility={listCovers ? 'no-hide-descendants' : 'auto'}
        style={styles.chat}
      >
        <View style={[styles.chat, { paddingLeft: twoPane ? 0 : insets.left, paddingRight: insets.right, paddingBottom: insets.bottom }]}>
          <View style={[styles.header, { borderColor: theme.border }]}>
            {!twoPane && <Button label="‹ 会话" onPress={() => setListOpen(true)} />}
            <Text numberOfLines={1} style={[styles.title, { color: theme.text }]}>
              {session.title}
            </Text>
            <Button
              label="长回答"
              accessibilityLabel="开始一段很长的假回答"
              disabled={session.status === 'running'}
              onPress={() => chatStore.startLongReply(sessionId)}
            />
          </View>
          <Conversation key={`list:${sessionId}`} sessionId={sessionId} list={list} />
          <Composer key={`composer:${sessionId}`} session={session} onSent={() => void list.current?.scrollToEnd({ animated: false })} />
        </View>
      </KeyboardAvoidingView>
    </View>
  );
}

const styles = StyleSheet.create({
  root: { flex: 1, flexDirection: 'row' },
  sidebar: { borderRightWidth: StyleSheet.hairlineWidth },
  cover: { position: 'absolute', left: 0, right: 0, bottom: 0, zIndex: 1 },
  hidden: { display: 'none' },
  chat: { flex: 1, minWidth: 0 },
  header: { flexDirection: 'row', alignItems: 'center', gap: 4, minHeight: 48, paddingHorizontal: 8, borderBottomWidth: StyleSheet.hairlineWidth },
  title: { flex: 1, fontSize: 16, fontWeight: '600', paddingHorizontal: 6 },
});
