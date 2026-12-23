import { StyleSheet, Text, View } from 'react-native';

import { useStrings } from '../i18n/strings';
import type { Computer } from '../sync/computer';
import { Button } from './Button';
import { useTheme } from './theme';
import { useComputer } from './useComputer';

/** Says why the computer is not connected. Nothing at all while it is. */
export function StatusBanner({ computer }: { computer: Computer }) {
  const theme = useTheme();
  const strings = useStrings();
  const status = useComputer(computer, (state) => state.status);
  if (status === 'online') return null;
  const canRetry = status !== 'connecting' && status !== 'reconnecting' && status !== 'revoked';
  return (
    <View accessibilityLiveRegion="polite" style={[styles.banner, { backgroundColor: theme.card, borderColor: theme.border }]}>
      <Text style={[styles.text, { color: canRetry ? theme.text : theme.muted }]}>{strings.status[status]}</Text>
      {canRetry && <Button label={strings.retry} onPress={computer.retryNow} />}
    </View>
  );
}

const styles = StyleSheet.create({
  banner: { flexDirection: 'row', alignItems: 'center', minHeight: 40, paddingHorizontal: 12, borderBottomWidth: StyleSheet.hairlineWidth },
  text: { flex: 1, fontSize: 13, lineHeight: 18, paddingVertical: 6 },
});
