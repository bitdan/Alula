import type { LegendListRef } from '@legendapp/list/react-native';
import { useCallback, useEffect, useRef, useState } from 'react';
import { Alert, StyleSheet, Text, View } from 'react-native';

import { Composer } from '../composer/Composer';
import { useStrings } from '../i18n/strings';
import type { Computer } from '../sync/computer';
import { Button } from './Button';
import { Conversation } from './Conversation';
import { ModeSheet } from './ModeSheet';
import { StatusBanner } from './StatusBanner';
import { useTheme } from './theme';
import { useComputer } from './useComputer';

type ChatPaneProps = {
  computer: Computer;
  sessionKey: string;
  /** The user can see it: it is not covered, and the app is in front. */
  isVisible: boolean;
  /** Absent when the list is next to it. */
  onShowList: (() => void) | undefined;
};

/** Mount with a key made of the computer and the session: everything in here belongs to one of each. */
export function ChatPane({ computer, sessionKey, isVisible, onShowList }: ChatPaneProps) {
  const theme = useTheme();
  const strings = useStrings();
  const session = useComputer(computer, (state) => state.sessions.find((candidate) => candidate.key === sessionKey));
  const isOnline = useComputer(computer, (state) => state.status === 'online');
  const [quotes, setQuotes] = useState(() => computer.getDraft(sessionKey).quotes);
  const [isModeOpen, setIsModeOpen] = useState(false);
  const list = useRef<LegendListRef>(null);

  useEffect(() => {
    void computer.openSession(sessionKey);
    return () => computer.closeSession(sessionKey);
  }, [computer, sessionKey]);

  const isUnseen = session?.state === 'done';
  useEffect(() => {
    if (isVisible && isUnseen && isOnline) void computer.markSeen(sessionKey);
  }, [computer, sessionKey, isVisible, isUnseen, isOnline]);

  const changeQuotes = useCallback(
    (next: readonly string[]) => {
      computer.setDraft(sessionKey, { quotes: next });
      setQuotes(next);
    },
    [computer, sessionKey],
  );
  const addQuote = useCallback(
    (text: string) => changeQuotes([...computer.getDraft(sessionKey).quotes, text.trim()]),
    [changeQuotes, computer, sessionKey],
  );
  const toggleMuted = async () => {
    const result = await computer.setMuted(sessionKey, !session?.muted);
    if (result !== 'ok') Alert.alert(strings.errors[result]);
  };
  const modeName = session?.modes.find((mode) => mode.id === session.mode)?.name ?? session?.mode;

  return (
    <View style={styles.container}>
      <View style={[styles.header, { borderColor: theme.border }]}>
        {onShowList && <Button label={`‹ ${strings.sessions}`} onPress={onShowList} />}
        <Text numberOfLines={1} style={[styles.title, { color: theme.text }]}>
          {session?.title}
        </Text>
        {session && <Button label={session.muted ? strings.unmute : strings.mute} disabled={!isOnline} onPress={() => void toggleMuted()} />}
        {session && modeName && (
          <Button
            kind={session.fullAuto ? 'danger' : 'outline'}
            label={modeName}
            accessibilityLabel={`${strings.mode}: ${modeName}`}
            onPress={() => setIsModeOpen(true)}
          />
        )}
      </View>
      <StatusBanner computer={computer} />
      <Conversation computer={computer} sessionKey={sessionKey} session={session} list={list} onQuote={addQuote} />
      {session && (
        <Composer
          computer={computer}
          session={session}
          quotes={quotes}
          onQuotesChange={changeQuotes}
          onSent={() => void list.current?.scrollToEnd({ animated: false })}
        />
      )}
      {session && isModeOpen && <ModeSheet computer={computer} session={session} onClose={() => setIsModeOpen(false)} />}
    </View>
  );
}

const styles = StyleSheet.create({
  container: { flex: 1 },
  header: { flexDirection: 'row', alignItems: 'center', gap: 4, minHeight: 48, paddingHorizontal: 8, borderBottomWidth: StyleSheet.hairlineWidth },
  title: { flex: 1, fontSize: 16, fontWeight: '600', paddingHorizontal: 6 },
});
