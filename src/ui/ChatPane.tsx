import { useCallback, useEffect, useState } from 'react';
import { Alert, StyleSheet, Text, View } from 'react-native';

import { Composer } from '../composer/Composer';
import { useStrings } from '../i18n/strings';
import type { Computer } from '../sync/computer';
import { Button } from './Button';
import { Conversation } from './Conversation';
import { nameOfMode } from './model';
import { ModeSheet } from './ModeSheet';
import { StatusBanner } from './StatusBanner';
import { useTheme } from './theme';
import { UnsentDraft } from './UnsentDraft';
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
  const live = session?.isGone ? undefined : session;
  const modeLabel = session && (nameOfMode(session) ?? (session.fullAuto ? strings.fullAuto : strings.mode));

  return (
    <View style={styles.container}>
      <View style={[styles.header, { borderColor: theme.border }]}>
        {onShowList && <Button label={`‹ ${strings.sessions}`} onPress={onShowList} />}
        <Text numberOfLines={1} style={[styles.title, { color: theme.text }]}>
          {session?.title}
        </Text>
        {live && <Button label={live.muted ? strings.unmute : strings.mute} disabled={!isOnline} onPress={() => void toggleMuted()} />}
        {live && (
          <Button
            kind={live.fullAuto ? 'danger' : 'outline'}
            label={modeLabel ?? ''}
            accessibilityLabel={`${strings.mode}: ${modeLabel}`}
            onPress={() => setIsModeOpen(true)}
          />
        )}
      </View>
      <StatusBanner computer={computer} />
      <Conversation computer={computer} sessionKey={sessionKey} session={session} onQuote={addQuote} />
      {live && <Composer computer={computer} session={live} quotes={quotes} onQuotesChange={changeQuotes} />}
      {session?.isGone && <UnsentDraft computer={computer} sessionKey={sessionKey} />}
      {live && isModeOpen && <ModeSheet computer={computer} session={live} onClose={() => setIsModeOpen(false)} />}
    </View>
  );
}

const styles = StyleSheet.create({
  container: { flex: 1 },
  header: { flexDirection: 'row', alignItems: 'center', gap: 4, minHeight: 48, paddingHorizontal: 8, borderBottomWidth: StyleSheet.hairlineWidth },
  title: { flex: 1, fontSize: 16, fontWeight: '600', paddingHorizontal: 6 },
});
