import { Plus } from 'lucide-react-native';
import { Alert, Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';

import { useStrings } from '../i18n/strings';
import { paired } from '../platform/paired';
import type { PairedComputer } from '../sync/pairedComputers';
import { BottomSheet } from './BottomSheet';
import { Button } from './Button';
import { Group, GroupRow } from './Group';
import { NotificationSettings } from './NotificationSettings';
import { useTheme } from './theme';
import { UpdateSettings } from './UpdateSettings';
import { useComputer } from './useComputer';

type AppSettingsProps = { computers: readonly PairedComputer[]; selected: PairedComputer; onAddComputer: () => void; onClose: () => void };

export function AppSettings({ computers, selected, onAddComputer, onClose }: AppSettingsProps) {
  const strings = useStrings();
  return (
    <BottomSheet title={strings.settings} onClose={onClose}>
      <ScrollView contentContainerStyle={styles.content}>
        <Group title={strings.computers}>
          {computers.map((item) => (
            <ComputerRow key={item.id} item={item} isSelected={item === selected} onClose={onClose} />
          ))}
          <GroupRow
            icon={Plus}
            label={strings.addComputer}
            onPress={() => {
              onClose();
              onAddComputer();
            }}
          />
        </Group>
        <NotificationSettings />
        <UpdateSettings />
      </ScrollView>
    </BottomSheet>
  );
}

function ComputerRow({ item, isSelected, onClose }: { item: PairedComputer; isSelected: boolean; onClose: () => void }) {
  const theme = useTheme();
  const strings = useStrings();
  const name = useComputer(item.computer, (state) => state.name) || (item.addresses[0] ?? '');
  const status = useComputer(item.computer, (state) => state.status);
  const waiting = useComputer(item.computer, (state) => state.sessions.filter((session) => session.state === 'asking').length);
  const remove = () =>
    Alert.alert(strings.removeComputer, strings.removeConfirm(name), [
      { text: strings.cancel, style: 'cancel' },
      { text: strings.removeComputer, style: 'destructive', onPress: () => void paired.forget(item.id) },
    ]);
  return (
    <View style={styles.computer}>
      <Pressable
        accessibilityRole="radio"
        accessibilityState={{ checked: isSelected }}
        onPress={() => {
          paired.select(item.id);
          onClose();
        }}
        style={styles.select}
      >
        <View style={[styles.dot, { backgroundColor: status === 'online' ? theme.ok : theme.muted }]} />
        <View style={styles.text}>
          <Text numberOfLines={1} style={[styles.name, isSelected && styles.strong, { color: theme.text }]}>
            {name}
          </Text>
          <Text style={[styles.small, { color: waiting > 0 ? theme.warning : theme.muted }]}>
            {waiting > 0 ? `${strings.waitingForYou} ${waiting}` : strings.status[status]}
          </Text>
        </View>
      </Pressable>
      <Button label={strings.removeComputer} onPress={remove} />
    </View>
  );
}

const styles = StyleSheet.create({
  content: { paddingHorizontal: 16, paddingTop: 4, paddingBottom: 20, gap: 18 },
  computer: { flexDirection: 'row', alignItems: 'center', minHeight: 60, paddingLeft: 14, paddingRight: 6 },
  select: { flex: 1, flexDirection: 'row', alignItems: 'center', gap: 12, paddingVertical: 10 },
  text: { flex: 1, gap: 2 },
  name: { fontSize: 16 },
  strong: { fontWeight: '600' },
  small: { fontSize: 13 },
  dot: { width: 8, height: 8, borderRadius: 4 },
});
