import { useEffect, useState } from 'react';
import { StyleSheet, Text } from 'react-native';

import { useStrings } from '../i18n/strings';
import { useTheme } from './theme';

/** Says that the agent is busy, also while it has nothing new to show. `since` is null when unknown. */
export function WorkingRow({ since }: { since: number | null }) {
  const theme = useTheme();
  const strings = useStrings();
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, []);
  // The computer's clock may be ahead of this one.
  const seconds = since === null ? 0 : Math.max(0, Math.floor((now - since) / 1000));
  return (
    <Text accessibilityLabel={strings.working} style={[styles.text, { color: theme.muted }]}>
      {strings.working}
      {seconds > 0 && ` · ${strings.took(seconds)}`}
    </Text>
  );
}

/** Says that the computer is still making the worktree. */
export function PreparingRow() {
  const theme = useTheme();
  return <Text style={[styles.text, { color: theme.muted }]}>{useStrings().preparingWorktree}</Text>;
}

const styles = StyleSheet.create({ text: { fontSize: 13, lineHeight: 20 } });
