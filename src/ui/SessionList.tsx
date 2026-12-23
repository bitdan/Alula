import { Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';

import { useSessions } from '../store/useChatStore';
import { useTheme } from './theme';

type SessionListProps = { selectedId: string; onSelect: (id: string) => void };

export function SessionList({ selectedId, onSelect }: SessionListProps) {
  const theme = useTheme();
  return (
    <ScrollView contentContainerStyle={styles.content}>
      <Text style={[styles.title, { color: theme.text }]}>会话</Text>
      {useSessions().map((session) => (
        <Pressable
          key={session.id}
          accessibilityRole="button"
          accessibilityState={{ selected: session.id === selectedId }}
          onPress={() => onSelect(session.id)}
          style={[styles.row, session.id === selectedId && { backgroundColor: theme.selected }]}
        >
          <Text numberOfLines={2} style={[styles.name, { color: theme.text }]}>
            {session.title}
          </Text>
          <View style={styles.meta}>
            <Text style={{ color: theme.muted, fontSize: 13 }}>
              {session.agent} · {session.repo}
            </Text>
            {session.status === 'running' && <Text style={{ color: theme.accent, fontSize: 13 }}>回答中</Text>}
          </View>
        </Pressable>
      ))}
    </ScrollView>
  );
}

const styles = StyleSheet.create({
  content: { padding: 8, gap: 2 },
  title: { fontSize: 20, fontWeight: '700', paddingHorizontal: 10, paddingVertical: 10 },
  row: { borderRadius: 10, padding: 10, gap: 4, minHeight: 56 },
  name: { fontSize: 15, lineHeight: 21 },
  meta: { flexDirection: 'row', justifyContent: 'space-between' },
});
