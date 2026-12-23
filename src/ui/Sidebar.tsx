import { Alert, Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';

import { useStrings } from '../i18n/strings';
import { paired } from '../platform/paired';
import type { LocalSession } from '../sync/computer';
import type { PairedComputer } from '../sync/pairedComputers';
import { Button } from './Button';
import { sortSessions } from './model';
import { NotificationSettings } from './NotificationSettings';
import { StatusBanner } from './StatusBanner';
import { useTheme } from './theme';
import { useComputer } from './useComputer';

type SidebarProps = {
  computers: readonly PairedComputer[];
  selected: PairedComputer;
  selectedKey: string | null;
  /** False while the conversation next to it already says so. */
  showStatus: boolean;
  onSelect: (sessionKey: string) => void;
  onAddComputer: () => void;
};

export function Sidebar({ computers, selected, selectedKey, showStatus, onSelect, onAddComputer }: SidebarProps) {
  const theme = useTheme();
  const strings = useStrings();
  const sessions = useComputer(selected.computer, (state) => state.sessions);
  const isOnline = useComputer(selected.computer, (state) => state.status === 'online');

  const remove = () => {
    const name = selected.computer.getState().name;
    Alert.alert(strings.removeComputer, strings.removeConfirm(name), [
      { text: strings.cancel, style: 'cancel' },
      { text: strings.removeComputer, style: 'destructive', onPress: () => void paired.forget(selected.id) },
    ]);
  };

  return (
    <ScrollView contentContainerStyle={styles.content}>
      <View style={styles.header}>
        <Text accessibilityRole="header" style={[styles.title, { color: theme.text }]}>
          {strings.computers}
        </Text>
        <Button label={`＋ ${strings.addComputer}`} onPress={onAddComputer} />
      </View>
      {computers.map((item) => (
        <ComputerRow key={item.id} item={item} isSelected={item === selected} onRemove={remove} />
      ))}
      {showStatus && <StatusBanner computer={selected.computer} />}
      <Text accessibilityRole="header" style={[styles.title, styles.sessions, { color: theme.text }]}>
        {strings.sessions}
      </Text>
      {sessions.length === 0 && isOnline && <Text style={[styles.empty, { color: theme.muted }]}>{strings.noSessions}</Text>}
      {sortSessions(sessions).map((session) => (
        <SessionRow key={session.key} session={session} isSelected={session.key === selectedKey} onPress={() => onSelect(session.key)} />
      ))}
      <NotificationSettings />
    </ScrollView>
  );
}

function ComputerRow({ item, isSelected, onRemove }: { item: PairedComputer; isSelected: boolean; onRemove: () => void }) {
  const theme = useTheme();
  const strings = useStrings();
  const name = useComputer(item.computer, (state) => state.name);
  const isOnline = useComputer(item.computer, (state) => state.status === 'online');
  const waiting = useComputer(item.computer, (state) => state.sessions.filter((session) => session.state === 'asking').length);
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityState={{ selected: isSelected }}
      onPress={() => paired.select(item.id)}
      style={[styles.computer, isSelected && { backgroundColor: theme.selected }]}
    >
      <Text style={{ color: isOnline ? theme.ok : theme.muted }}>{isOnline ? '●' : '○'}</Text>
      <Text numberOfLines={1} style={[styles.name, styles.fill, { color: theme.text }]}>
        {name || item.addresses[0]}
      </Text>
      {waiting > 0 && !isSelected && (
        <Text style={[styles.small, { color: theme.accent }]}>
          {strings.waitingForYou} {waiting}
        </Text>
      )}
      {isSelected && <Button label={strings.removeComputer} onPress={onRemove} />}
    </Pressable>
  );
}

function SessionRow({ session, isSelected, onPress }: { session: LocalSession; isSelected: boolean; onPress: () => void }) {
  const theme = useTheme();
  const strings = useStrings();
  const stateColor = { asking: theme.accent, failed: theme.danger, preparing: theme.muted, running: theme.muted, done: theme.ok, idle: theme.muted }[
    session.state
  ];
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityState={{ selected: isSelected }}
      onPress={onPress}
      style={[styles.session, isSelected && { backgroundColor: theme.selected }]}
    >
      <Text numberOfLines={2} style={[styles.name, { color: theme.text }]}>
        {session.title}
      </Text>
      <View style={styles.meta}>
        <Text numberOfLines={1} style={[styles.small, styles.fill, { color: theme.muted }]}>
          {[strings.agents[session.agent] ?? session.agent, session.folder, session.branch, session.muted ? strings.muted : ''].filter(Boolean).join(' · ')}
        </Text>
        {session.fullAuto && <Text style={[styles.badge, { color: theme.danger, borderColor: theme.danger }]}>{strings.fullAuto}</Text>}
        <Text style={[styles.small, session.state === 'asking' && styles.strong, { color: stateColor }]}>{session.isGone ? strings.gone : strings.states[session.state]}</Text>
      </View>
    </Pressable>
  );
}

const styles = StyleSheet.create({
  content: { padding: 8, gap: 2 },
  header: { flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between' },
  title: { fontSize: 18, fontWeight: '700', paddingHorizontal: 10, paddingVertical: 8 },
  sessions: { marginTop: 8 },
  empty: { fontSize: 14, padding: 10 },
  computer: { flexDirection: 'row', alignItems: 'center', gap: 8, borderRadius: 10, paddingHorizontal: 10, minHeight: 48 },
  session: { borderRadius: 10, padding: 10, gap: 4, minHeight: 56 },
  name: { fontSize: 15, lineHeight: 21 },
  fill: { flex: 1 },
  meta: { flexDirection: 'row', alignItems: 'center', gap: 6 },
  small: { fontSize: 13 },
  strong: { fontWeight: '700' },
  badge: { fontSize: 11, fontWeight: '700', borderWidth: 1, borderRadius: 4, paddingHorizontal: 4 },
});
