import { useEffect, useState } from 'react';
import { BackHandler, StyleSheet, Text, useWindowDimensions, View } from 'react-native';
import { KeyboardAvoidingView } from 'react-native-keyboard-controller';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { useStrings } from '../i18n/strings';
import { askToNotify } from '../platform/notifications';
import { paired } from '../platform/paired';
import type { PairedComputer } from '../sync/pairedComputers';
import { AppSettings } from './AppSettings';
import { ChatPane } from './ChatPane';
import { layoutFor } from './layout';
import { NewChat, type NewChatStart } from './NewChat';
import { SessionList } from './SessionList';
import { useTheme } from './theme';
import { useComputer, usePaired } from './useComputer';

type ShellProps = {
  computers: readonly PairedComputer[];
  selected: PairedComputer;
  sessionKey: string | null;
  /** Goes up when a session was opened from a notification. */
  opened: number;
  isForeground: boolean;
  onAddComputer: () => void;
};

/**
 * Both panes stay mounted in the same place of the tree at every width. In one-pane mode the list
 * covers the conversation instead of replacing it, so rotating or resizing loses nothing.
 */
export function Shell({ computers, selected, sessionKey: lastSession, opened, isForeground, onAddComputer }: ShellProps) {
  const theme = useTheme();
  const strings = useStrings();
  const insets = useSafeAreaInsets();
  const { width } = useWindowDimensions();
  // A session that never started leaves nothing behind when it goes, so there is only the list to go back to.
  const isKnown = useComputer(
    selected.computer,
    ({ sessions, conversations }) => lastSession !== null && (conversations.has(lastSession) || sessions.some(({ key }) => key === lastSession)),
  );
  const sessionKey = isKnown ? lastSession : null;
  const { twoPane, sidebarWidth } = layoutFor(width);
  const [isListOpen, setIsListOpen] = useState(sessionKey === null);
  const [isSettingsOpen, setIsSettingsOpen] = useState(false);
  const [newChat, setNewChat] = useState<NewChatStart | null>(null);
  const [lastOpened, setLastOpened] = useState(opened);
  if (lastOpened !== opened) {
    setLastOpened(opened);
    setIsListOpen(false);
  }
  const listCovers = !twoPane && (isListOpen || sessionKey === null);
  const chatOnly = !twoPane && !listCovers;

  const { staysConnected } = usePaired().settings;
  useEffect(() => {
    if (staysConnected) void askToNotify();
  }, [staysConnected]);

  useEffect(() => {
    if (!chatOnly) return;
    const subscription = BackHandler.addEventListener('hardwareBackPress', () => {
      setIsListOpen(true);
      return true;
    });
    return () => subscription.remove();
  }, [chatOnly]);

  const select = (key: string) => {
    paired.rememberSession(selected.id, key);
    setIsListOpen(false);
  };

  return (
    <View style={[styles.root, { backgroundColor: listCovers ? theme.grouped : theme.background, paddingTop: insets.top }]}>
      <KeyboardAvoidingView
        behavior="padding"
        keyboardVerticalOffset={-insets.bottom}
        enabled={twoPane || listCovers}
        style={[
          { backgroundColor: theme.grouped, borderColor: theme.border, paddingLeft: insets.left, paddingBottom: insets.bottom },
          twoPane && [styles.sidebar, { width: sidebarWidth + insets.left }],
          listCovers && [styles.cover, { top: insets.top, paddingRight: insets.right }],
          chatOnly && styles.hidden,
        ]}
      >
        <SessionList
          selected={selected}
          selectedKey={twoPane ? sessionKey : null}
          showStatus={!twoPane || sessionKey === null}
          onSelect={select}
          onSettings={() => setIsSettingsOpen(true)}
          onNewChat={setNewChat}
        />
      </KeyboardAvoidingView>
      <KeyboardAvoidingView
        behavior="padding"
        keyboardVerticalOffset={-insets.bottom}
        accessibilityElementsHidden={listCovers}
        importantForAccessibility={listCovers ? 'no-hide-descendants' : 'auto'}
        style={styles.chat}
      >
        <View style={[styles.chat, { paddingLeft: twoPane ? 0 : insets.left, paddingRight: insets.right, paddingBottom: insets.bottom }]}>
          {sessionKey === null ? (
            <View style={styles.empty}>
              <Text style={{ color: theme.muted }}>{strings.chooseSession}</Text>
            </View>
          ) : (
            <ChatPane
              key={`${selected.id}/${sessionKey}`}
              computer={selected.computer}
              sessionKey={sessionKey}
              isVisible={isForeground && !listCovers}
              onShowList={twoPane ? undefined : () => setIsListOpen(true)}
              onOpen={select}
              onNewChat={setNewChat}
            />
          )}
        </View>
      </KeyboardAvoidingView>
      {isSettingsOpen && (
        <AppSettings computers={computers} selected={selected} onAddComputer={onAddComputer} onClose={() => setIsSettingsOpen(false)} />
      )}
      {newChat && <NewChat computer={selected.computer} start={newChat} onClose={() => setNewChat(null)} onOpen={select} />}
    </View>
  );
}

const styles = StyleSheet.create({
  root: { flex: 1, flexDirection: 'row' },
  sidebar: { borderRightWidth: StyleSheet.hairlineWidth },
  cover: { position: 'absolute', left: 0, right: 0, bottom: 0, zIndex: 1 },
  hidden: { display: 'none' },
  chat: { flex: 1, minWidth: 0 },
  empty: { flex: 1, alignItems: 'center', justifyContent: 'center' },
});
