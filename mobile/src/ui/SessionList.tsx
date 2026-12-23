import { BellOff, ChevronDown, ChevronRight, Plus, Settings, ShieldAlert } from 'lucide-react-native';
import { useEffect, useState } from 'react';
import { Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';

import { useStrings } from '../i18n/strings';
import { updater } from '../platform/updates';
import type { LocalSession } from '../sync/computer';
import type { PairedComputer } from '../sync/pairedComputers';
import { Group } from './Group';
import { IconButton } from './IconButton';
import { useKeptMap } from './kept';
import { groupSessions, isActive, matches, timeAgo, type ProjectGroup } from './model';
import type { NewChatStart } from './NewChat';
import { SearchBox } from './SearchBox';
import { StatusBanner } from './StatusBanner';
import { useTheme } from './theme';
import { UpdateCard } from './UpdateCard';
import { useComputer } from './useComputer';

type SessionListProps = {
  selected: PairedComputer;
  selectedKey: string | null;
  /** False while the conversation next to it already says so. */
  showStatus: boolean;
  onSelect: (sessionKey: string) => void;
  onSettings: () => void;
  onNewChat: (start: NewChatStart) => void;
};

export function SessionList({ selected, selectedKey, showStatus, onSelect, onSettings, onNewChat }: SessionListProps) {
  const theme = useTheme();
  const strings = useStrings();
  const { computer } = selected;
  const sessions = useComputer(computer, (state) => state.sessions);
  const name = useComputer(computer, (state) => state.name);
  const isOnline = useComputer(computer, (state) => state.status === 'online');
  const mayStart = useComputer(computer, (state) => state.access !== 'read');
  const now = useNow();
  const [query, setQuery] = useState('');
  const found = sessions.filter(({ title, folder, project, branch }) => matches(query, title, folder, project?.name ?? '', branch ?? ''));
  const { waiting, projects } = groupSessions(found);
  const [folds, setFold] = useKeptMap<boolean>(`folds/${selected.id}`);
  const row = (session: LocalSession, inProject: boolean) => (
    <SessionRow
      key={session.key}
      session={session}
      now={now}
      inProject={inProject}
      isSelected={session.key === selectedKey}
      onPress={() => onSelect(session.key)}
    />
  );

  return (
    <View style={styles.fill}>
      <View style={styles.header}>
        <Pressable accessibilityRole="button" accessibilityLabel={`${strings.computers}: ${name}`} onPress={onSettings} style={styles.fill}>
          <Text accessibilityRole="header" style={[styles.title, { color: theme.text }]}>
            {strings.sessions}
          </Text>
          <View style={styles.meta}>
            <View style={[styles.dot, { backgroundColor: isOnline ? theme.ok : theme.muted }]} />
            <Text numberOfLines={1} style={[styles.small, styles.shrink, { color: theme.muted }]}>
              {name || selected.addresses[0]}
            </Text>
          </View>
        </Pressable>
        <IconButton icon={Settings} label={strings.settings} onPress={onSettings} />
      </View>
      {showStatus && <StatusBanner computer={computer} />}
      <ScrollView keyboardShouldPersistTaps="handled" keyboardDismissMode="on-drag" contentContainerStyle={styles.content}>
        {updater && <UpdateCard updater={updater} isBrief />}
        {found.length === 0 && (query !== '' || isOnline) && (
          <Text style={[styles.empty, { color: theme.muted }]}>{query === '' ? strings.noSessions : strings.nothingFound}</Text>
        )}
        <Group title={strings.waitingForYou}>{waiting.map((session) => row(session, false))}</Group>
        {projects.map((group, index) => {
          // Like on the computer: the project in use is open, and searching looks into all of them.
          const isOpen = query !== '' || (folds.get(group.key) ?? index === 0);
          return (
            <Group
              key={group.key}
              header={
                <ProjectHeader
                  group={group}
                  isOpen={isOpen}
                  onToggle={() => setFold(group.key, !isOpen)}
                  onNewChat={mayStart && isOnline ? () => onNewChat(group.project ? { project: group.project } : { folder: group.name }) : undefined}
                />
              }
            >
              {group.sessions.filter((session) => isOpen || isActive(session) || session.key === selectedKey).map((session) => row(session, true))}
            </Group>
          );
        })}
      </ScrollView>
      <View style={styles.footer}>
        <SearchBox onChange={setQuery} />
        {mayStart && <IconButton icon={Plus} kind="filled" label={strings.newChat} size={48} disabled={!isOnline} onPress={() => onNewChat({})} />}
      </View>
    </View>
  );
}

function useNow(): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 30_000);
    return () => clearInterval(timer);
  }, []);
  return now;
}

type ProjectHeaderProps = { group: ProjectGroup; isOpen: boolean; onToggle: () => void; onNewChat: (() => void) | undefined };

function ProjectHeader({ group, isOpen, onToggle, onNewChat }: ProjectHeaderProps) {
  const theme = useTheme();
  const strings = useStrings();
  const Chevron = isOpen ? ChevronDown : ChevronRight;
  return (
    <View style={styles.project}>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={`${group.name}, ${group.sessions.length}`}
        accessibilityState={{ expanded: isOpen }}
        onPress={onToggle}
        style={({ pressed }) => [styles.projectName, pressed && styles.pressed]}
      >
        <Chevron color={theme.muted} size={18} />
        <Text numberOfLines={1} style={[styles.name, styles.strong, styles.shrink, { color: theme.text }]}>
          {group.name}
        </Text>
        <Text style={[styles.small, { color: theme.muted }]}>{group.sessions.length}</Text>
      </Pressable>
      {onNewChat && <IconButton icon={Plus} label={strings.newChatHere(group.name)} onPress={onNewChat} />}
    </View>
  );
}

type SessionRowProps = { session: LocalSession; now: number; inProject: boolean; isSelected: boolean; onPress: () => void };

function SessionRow({ session, now, inProject, isSelected, onPress }: SessionRowProps) {
  const theme = useTheme();
  const strings = useStrings();
  const stateColor = { asking: theme.warning, failed: theme.danger, preparing: theme.muted, running: theme.accent, done: theme.ok, idle: theme.muted }[session.state];
  // Under its project only a folder inside it is worth a word.
  const folder = inProject && session.folder === (session.project?.name ?? session.folder) ? null : session.folder;
  const state = session.isGone ? strings.gone : strings.states[session.state] || timeAgo(session.touched, now, strings.times);
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityState={{ selected: isSelected }}
      onPress={onPress}
      style={({ pressed }) => [styles.session, (isSelected || pressed) && { backgroundColor: theme.selected }]}
    >
      <View style={styles.meta}>
        <Text numberOfLines={1} style={[styles.name, styles.fill, { color: theme.text }]}>
          {session.title}
        </Text>
        <Text style={[styles.small, session.state === 'asking' && styles.strong, { color: stateColor }]}>{state}</Text>
      </View>
      <View style={styles.meta}>
        <Text numberOfLines={1} style={[styles.small, styles.shrink, { color: theme.muted }]}>
          {[strings.agents[session.agent] ?? session.agent, folder, session.branch].filter(Boolean).join(' · ')}
        </Text>
        {session.fullAuto && <ShieldAlert accessibilityLabel={strings.fullAuto} color={theme.warning} size={14} />}
        {session.muted && <BellOff accessibilityLabel={strings.muted} color={theme.muted} size={14} />}
      </View>
    </Pressable>
  );
}

const styles = StyleSheet.create({
  fill: { flex: 1 },
  shrink: { flexShrink: 1 },
  header: { flexDirection: 'row', alignItems: 'center', paddingLeft: 20, paddingRight: 10, paddingVertical: 10 },
  title: { fontSize: 26, fontWeight: '700' },
  dot: { width: 8, height: 8, borderRadius: 4 },
  content: { paddingHorizontal: 12, paddingTop: 6, paddingBottom: 12, gap: 10 },
  empty: { fontSize: 14, padding: 14 },
  project: { flexDirection: 'row', alignItems: 'center', minHeight: 44 },
  projectName: { flex: 1, flexDirection: 'row', alignItems: 'center', gap: 6, minHeight: 44, paddingLeft: 6 },
  pressed: { opacity: 0.6 },
  session: { gap: 3, minHeight: 60, justifyContent: 'center', paddingHorizontal: 14, paddingVertical: 10 },
  name: { fontSize: 16, lineHeight: 22 },
  meta: { flexDirection: 'row', alignItems: 'center', gap: 8 },
  small: { fontSize: 13 },
  strong: { fontWeight: '700' },
  footer: { flexDirection: 'row', alignItems: 'center', gap: 10, paddingHorizontal: 12, paddingVertical: 8 },
});
