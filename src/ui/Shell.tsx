import { useEffect, useState } from 'react';
import { BackHandler, StyleSheet, Text, useWindowDimensions, View } from 'react-native';
import { KeyboardAvoidingView } from 'react-native-keyboard-controller';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { useStrings } from '../i18n/strings';
import { paired } from '../platform/paired';
import type { PairedComputer } from '../sync/pairedComputers';
import { ChatPane } from './ChatPane';
import { layoutFor } from './layout';
import { Sidebar } from './Sidebar';
import { useTheme } from './theme';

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
export function Shell({ computers, selected, sessionKey, opened, isForeground, onAddComputer }: ShellProps) {
  const theme = useTheme();
  const strings = useStrings();
  const insets = useSafeAreaInsets();
  const { width } = useWindowDimensions();
  const { twoPane, sidebarWidth } = layoutFor(width);
  const [isListOpen, setIsListOpen] = useState(sessionKey === null);
  const [lastOpened, setLastOpened] = useState(opened);
  if (lastOpened !== opened) {
    setLastOpened(opened);
    setIsListOpen(false);
  }
  const listCovers = !twoPane && (isListOpen || sessionKey === null);
  const chatOnly = !twoPane && !listCovers;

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
    <View style={[styles.root, { backgroundColor: theme.background, paddingTop: insets.top }]}>
      <View
        style={[
          { backgroundColor: theme.sidebar, borderColor: theme.border, paddingLeft: insets.left, paddingBottom: insets.bottom },
          twoPane && [styles.sidebar, { width: sidebarWidth + insets.left }],
          listCovers && [styles.cover, { top: insets.top, paddingRight: insets.right }],
          chatOnly && styles.hidden,
        ]}
      >
        <Sidebar
          computers={computers}
          selected={selected}
          selectedKey={twoPane ? sessionKey : null}
          showStatus={!twoPane || sessionKey === null}
          onSelect={select}
          onAddComputer={onAddComputer}
        />
      </View>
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
            />
          )}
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
  empty: { flex: 1, alignItems: 'center', justifyContent: 'center' },
});
