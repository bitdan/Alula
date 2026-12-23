import { useEffect, useState } from 'react';
import { AppState, StyleSheet, Switch, Text, View } from 'react-native';

import { useStrings } from '../i18n/strings';
import { background } from '../platform/background';
import { askToNotify } from '../platform/notifications';
import { paired } from '../platform/paired';
import { Button } from './Button';
import { useTheme } from './theme';
import { usePaired } from './useComputer';

const readAllowed = () => ({ canNotify: background?.canNotify() ?? false, isUnrestricted: background?.isUnrestricted() ?? false });

/** Nothing on devices that cannot stay connected in the background. */
export function NotificationSettings() {
  const theme = useTheme();
  const strings = useStrings();
  const { settings } = usePaired();
  const [allowed, setAllowed] = useState(readAllowed);
  const { staysConnected, notifiesDone } = settings;

  useEffect(() => {
    if (staysConnected) void askToNotify().then(() => setAllowed(readAllowed()));
  }, [staysConnected]);
  useEffect(() => {
    // Both are changed outside the app.
    const subscription = AppState.addEventListener('change', (state) => state === 'active' && setAllowed(readAllowed()));
    return () => subscription.remove();
  }, []);

  if (!background) return null;
  return (
    <View style={styles.container}>
      <Text accessibilityRole="header" style={[styles.title, { color: theme.text }]}>
        {strings.notifications}
      </Text>
      <Row label={strings.staysConnected} value={staysConnected} onChange={(value) => paired.changeSettings({ staysConnected: value })} />
      {staysConnected && (
        <>
          <Row label={strings.notifiesDone} value={notifiesDone} onChange={(value) => paired.changeSettings({ notifiesDone: value })} />
          <Text style={[styles.hint, { color: theme.muted }]}>{strings.staysConnectedHint}</Text>
          {!allowed.canNotify && <Text style={[styles.hint, { color: theme.danger }]}>{strings.notificationsBlocked}</Text>}
          {!allowed.isUnrestricted && <Button kind="outline" label={strings.allowBackground} onPress={() => background?.askUnrestricted()} />}
        </>
      )}
    </View>
  );
}

function Row({ label, value, onChange }: { label: string; value: boolean; onChange: (value: boolean) => void }) {
  const theme = useTheme();
  return (
    <View style={styles.row}>
      <Text style={[styles.label, { color: theme.text }]}>{label}</Text>
      <Switch accessibilityLabel={label} value={value} onValueChange={onChange} />
    </View>
  );
}

const styles = StyleSheet.create({
  container: { marginTop: 16, gap: 4 },
  title: { fontSize: 18, fontWeight: '700', paddingHorizontal: 10, paddingVertical: 8 },
  row: { flexDirection: 'row', alignItems: 'center', gap: 8, minHeight: 48, paddingHorizontal: 10 },
  label: { flex: 1, fontSize: 15 },
  hint: { fontSize: 13, lineHeight: 19, paddingHorizontal: 10, paddingBottom: 6 },
});
