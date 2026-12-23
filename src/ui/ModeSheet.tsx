import { useState } from 'react';
import { Alert, Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';

import { useStrings } from '../i18n/strings';
import { confirmOwner } from '../platform/unlock';
import type { PermissionMode } from '../protocol/types';
import type { Computer, LocalSession } from '../sync/computer';
import { Sheet } from './Sheet';
import { useTheme } from './theme';
import { useComputer } from './useComputer';

type ModeSheetProps = { computer: Computer; session: LocalSession; onClose: () => void };

export function ModeSheet({ computer, session, onClose }: ModeSheetProps) {
  const theme = useTheme();
  const strings = useStrings();
  const access = useComputer(computer, (state) => state.access);
  const isOnline = useComputer(computer, (state) => state.status === 'online');
  const [isChanging, setIsChanging] = useState(false);

  const change = async (mode: PermissionMode) => {
    if (mode.fullAuto) {
      const unlocked = await confirmOwner(strings.unlockReason);
      if (unlocked === 'no_screen_lock') Alert.alert(strings.noScreenLock);
      if (unlocked !== 'unlocked') return;
    }
    const result = await computer.setMode(session.key, mode.id);
    if (result === 'ok') onClose();
    else Alert.alert(result === 'failed' ? strings.modeNotChanged : strings.errors[result]);
  };
  const choose = (mode: PermissionMode) => {
    if (mode.id === session.mode) {
      onClose();
      return;
    }
    setIsChanging(true);
    change(mode)
      .catch(() => Alert.alert(strings.errors.failed))
      .finally(() => setIsChanging(false));
  };

  return (
    <Sheet title={strings.mode} onClose={onClose}>
      <ScrollView contentContainerStyle={styles.content}>
        {session.modes.length === 0 && <Text style={[styles.name, { color: theme.muted }]}>{strings.noModes}</Text>}
        {session.modes.map((mode) => {
          const isCurrent = mode.id === session.mode;
          const isLocked = access === 'read' || (mode.fullAuto && access !== 'full_auto');
          const disabled = isLocked || isChanging || !isOnline;
          return (
            <Pressable
              key={mode.id}
              accessibilityRole="radio"
              accessibilityState={{ checked: isCurrent, disabled }}
              disabled={disabled}
              onPress={() => choose(mode)}
              style={[styles.mode, { borderColor: isCurrent ? theme.accent : theme.border, opacity: disabled && !isCurrent ? 0.5 : 1 }]}
            >
              <Text style={{ color: isCurrent ? theme.accent : theme.muted }}>{isCurrent ? '◉' : '○'}</Text>
              <View style={styles.text}>
                <Text style={[styles.name, { color: mode.fullAuto ? theme.danger : theme.text }]}>{mode.name}</Text>
                {mode.fullAuto && (
                  <Text style={[styles.note, { color: theme.muted }]}>
                    {access === 'full_auto' ? strings.fullAutoWarning : strings.fullAutoNeedsAccess}
                  </Text>
                )}
              </View>
            </Pressable>
          );
        })}
      </ScrollView>
    </Sheet>
  );
}

const styles = StyleSheet.create({
  content: { padding: 16, gap: 10 },
  mode: { flexDirection: 'row', alignItems: 'center', gap: 12, borderWidth: 1, borderRadius: 12, padding: 14, minHeight: 52 },
  text: { flex: 1, gap: 2 },
  name: { fontSize: 16 },
  note: { fontSize: 13, lineHeight: 18 },
});
