import { addNetworkStateListener, getNetworkStateAsync, type NetworkState } from 'expo-network';
import { useEffect, useState } from 'react';
import { AppState, StyleSheet, Text, View } from 'react-native';
import { SafeAreaView } from 'react-native-safe-area-context';

import { useStrings } from '../i18n/strings';
import { openFromNotification, startNotifications } from '../platform/notifications';
import { paired } from '../platform/paired';
import { startUpdates } from '../platform/updates';
import { Button } from './Button';
import { PairScreen } from './PairScreen';
import { Sheet } from './Sheet';
import { Shell } from './Shell';
import { useTheme } from './theme';
import { usePaired } from './useComputer';

export function Root() {
  const theme = useTheme();
  const strings = useStrings();
  const { isReady, computers, selectedId, lastSessions, opened } = usePaired();
  const [loadFailed, setLoadFailed] = useState(false);
  const [isAdding, setIsAdding] = useState(false);
  const isForeground = useForeground();
  useNetwork();
  useEffect(startNotifications, []);
  useEffect(startUpdates, []);

  useEffect(() => {
    if (!isReady && !loadFailed) paired.load().then(openFromNotification, () => setLoadFailed(true));
  }, [isReady, loadFailed]);

  const selected = computers.find((item) => item.id === selectedId) ?? computers[0];
  if (selected) {
    return (
      <>
        <Shell
          computers={computers}
          selected={selected}
          sessionKey={lastSessions[selected.id] ?? null}
          opened={opened}
          isForeground={isForeground}
          onAddComputer={() => setIsAdding(true)}
        />
        {isAdding && (
          <Sheet title={strings.addComputer} onClose={() => setIsAdding(false)}>
            <PairScreen onPaired={() => setIsAdding(false)} />
          </Sheet>
        )}
      </>
    );
  }
  return (
    <SafeAreaView style={[styles.container, { backgroundColor: theme.background }]}>
      {isReady && <PairScreen onPaired={() => undefined} />}
      {loadFailed && (
        <View style={styles.failed}>
          <Text style={[styles.text, { color: theme.text }]}>{strings.loadError}</Text>
          <Button kind="filled" label={strings.retry} onPress={() => setLoadFailed(false)} />
        </View>
      )}
    </SafeAreaView>
  );
}

function useForeground(): boolean {
  const [isForeground, setIsForeground] = useState(AppState.currentState !== 'background');
  useEffect(() => {
    const subscription = AppState.addEventListener('change', (state) => {
      if (state !== 'inactive') setIsForeground(state === 'active');
    });
    return () => subscription.remove();
  }, []);
  return isForeground;
}

function useNetwork(): void {
  useEffect(() => {
    // Only a clear "no": the computer may be on a network without internet access.
    const report = (state: NetworkState) => paired.setNetwork(state.isConnected !== false);
    getNetworkStateAsync().then(report, () => undefined);
    const subscription = addNetworkStateListener(report);
    return () => subscription.remove();
  }, []);
}

const styles = StyleSheet.create({
  container: { flex: 1 },
  failed: { flex: 1, alignItems: 'center', justifyContent: 'center', gap: 12, padding: 24 },
  text: { fontSize: 15, textAlign: 'center' },
});
