import { Bell, BellOff, ChevronLeft, Ellipsis, MessageSquarePlus, ShieldAlert } from 'lucide-react-native';
import { useCallback, useEffect, useState } from 'react';
import { Alert, ScrollView, StyleSheet, Text, View } from 'react-native';

import { Composer } from '../composer/Composer';
import { useStrings } from '../i18n/strings';
import type { Computer } from '../sync/computer';
import { BottomSheet } from './BottomSheet';
import { Conversation } from './Conversation';
import { Group, GroupRow } from './Group';
import { IconButton } from './IconButton';
import type { NewChatStart } from './NewChat';
import { SessionSettings } from './SessionSettings';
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
  onOpen: (sessionKey: string) => void;
  onNewChat: (start: NewChatStart) => void;
};

/** Mount with a key made of the computer and the session: everything in here belongs to one of each. */
export function ChatPane({ computer, sessionKey, isVisible, onShowList, onOpen, onNewChat }: ChatPaneProps) {
  const theme = useTheme();
  const strings = useStrings();
  const session = useComputer(computer, (state) => state.sessions.find((candidate) => candidate.key === sessionKey));
  const isOnline = useComputer(computer, (state) => state.status === 'online');
  const access = useComputer(computer, (state) => state.access);
  const [quotes, setQuotes] = useState(() => computer.getDraft(sessionKey).quotes);
  const [sheet, setSheet] = useState<'menu' | 'settings' | null>(null);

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
  const closeSheet = () => setSheet(null);
  const toggleMuted = async () => {
    closeSheet();
    const result = await computer.setMuted(sessionKey, !session?.muted);
    if (result !== 'ok') Alert.alert(strings.errors[result]);
  };
  const live = session?.isGone ? undefined : session;
  const place = session ? [strings.agents[session.agent] ?? session.agent, session.folder, session.branch].filter(Boolean).join(' · ') : '';

  return (
    <View style={styles.container}>
      <View style={[styles.header, { borderColor: theme.border }]}>
        <View style={styles.side}>{onShowList && <IconButton icon={ChevronLeft} label={strings.sessions} onPress={onShowList} />}</View>
        <View style={styles.heading}>
          <Text accessibilityRole="header" numberOfLines={1} style={[styles.title, { color: theme.text }]}>
            {session?.title}
          </Text>
          <View style={styles.place}>
            {live?.fullAuto && <ShieldAlert accessibilityLabel={strings.fullAuto} color={theme.warning} size={13} />}
            <Text numberOfLines={1} style={[styles.small, { color: theme.muted }]}>
              {place}
            </Text>
          </View>
        </View>
        <View style={styles.side}>{live && <IconButton icon={Ellipsis} label={strings.more} onPress={() => setSheet('menu')} />}</View>
      </View>
      <StatusBanner computer={computer} />
      <Conversation computer={computer} sessionKey={sessionKey} session={session} onQuote={addQuote} />
      {live && <Composer computer={computer} session={live} quotes={quotes} onQuotesChange={changeQuotes} onSettings={() => setSheet('settings')} />}
      {session?.isGone && <UnsentDraft computer={computer} sessionKey={sessionKey} />}
      {live && sheet === 'settings' && (
        <SessionSettings
          computer={computer}
          session={live}
          onClose={closeSheet}
          onOpen={onOpen}
          onNewChat={(agent) => onNewChat({ folder: live.folder, ...(live.project && { project: live.project }), agent })}
        />
      )}
      {live && sheet === 'menu' && (
        <BottomSheet title={live.title} onClose={closeSheet} closeLabel={strings.close}>
          <ScrollView contentContainerStyle={styles.menu}>
            <Group>
              {live.model !== null && access !== 'read' && (
                <GroupRow
                  icon={MessageSquarePlus}
                  label={strings.newChatHere(live.folder)}
                  disabled={!isOnline}
                  onPress={() => {
                    closeSheet();
                    onNewChat({ folder: live.folder, ...(live.project && { project: live.project }), agent: live.agent });
                  }}
                />
              )}
              <GroupRow
                icon={live.muted ? Bell : BellOff}
                label={live.muted ? strings.unmute : strings.mute}
                note={strings.muteHint}
                disabled={!isOnline}
                onPress={() => void toggleMuted()}
              />
            </Group>
          </ScrollView>
        </BottomSheet>
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  container: { flex: 1 },
  header: { flexDirection: 'row', alignItems: 'center', minHeight: 56, paddingHorizontal: 6, borderBottomWidth: StyleSheet.hairlineWidth },
  side: { width: 44, alignItems: 'center' },
  heading: { flex: 1, alignItems: 'center', gap: 1, paddingHorizontal: 4 },
  title: { fontSize: 16, fontWeight: '600' },
  place: { flexDirection: 'row', alignItems: 'center', gap: 4, maxWidth: '100%' },
  small: { fontSize: 12, flexShrink: 1 },
  menu: { paddingHorizontal: 16, paddingTop: 4, paddingBottom: 20 },
});
