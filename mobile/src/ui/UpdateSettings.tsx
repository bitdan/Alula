import { StyleSheet, Text, View } from 'react-native';

import { useStrings } from '../i18n/strings';
import { installedVersion, updater } from '../platform/updates';
import type { Updater } from '../update/updater';
import { Group, GroupRow } from './Group';
import { useTheme } from './theme';
import { UpdateCard } from './UpdateCard';
import { useUpdate } from './useUpdate';

/** Nothing on devices where the app cannot install its own updates. */
export function UpdateSettings() {
  const strings = useStrings();
  if (installedVersion === null) return null;
  return (
    <View style={styles.container}>
      <Group title={strings.update.title}>
        <VersionRow version={installedVersion} hint={updater ? '' : strings.update.off} />
        {updater && <CheckRow updater={updater} />}
      </Group>
      {updater && <UpdateCard updater={updater} />}
    </View>
  );
}

function VersionRow({ version, hint }: { version: string; hint: string }) {
  const theme = useTheme();
  const strings = useStrings();
  return (
    <View style={styles.row}>
      <View style={styles.text}>
        <Text style={[styles.label, { color: theme.text }]}>{strings.update.installed}</Text>
        {hint !== '' && <Text style={[styles.hint, { color: theme.muted }]}>{hint}</Text>}
      </View>
      <Text style={[styles.value, { color: theme.muted }]}>{version}</Text>
    </View>
  );
}

function CheckRow({ updater }: { updater: Updater }) {
  const strings = useStrings();
  const { check, step, release } = useUpdate(updater);
  const isBusy = check === 'checking' || (step !== 'offered' && step !== 'ready');
  const note = check === 'idle' && release ? strings.update.available(release.version) : strings.update.checks[check];
  return <GroupRow label={strings.update.check} note={note} disabled={isBusy} onPress={() => void updater.checkNow()} />;
}

const styles = StyleSheet.create({
  container: { gap: 8 },
  row: { flexDirection: 'row', alignItems: 'center', gap: 12, minHeight: 52, paddingHorizontal: 14, paddingVertical: 10 },
  text: { flex: 1, gap: 2 },
  label: { fontSize: 16 },
  hint: { fontSize: 13, lineHeight: 18 },
  value: { fontSize: 15 },
});
