import { Pressable, StyleSheet, Text } from 'react-native';

import { useTheme } from './theme';

type ButtonProps = {
  label: string;
  onPress: () => void;
  kind?: 'plain' | 'filled' | 'danger';
  disabled?: boolean;
  accessibilityLabel?: string;
};

export function Button({ label, onPress, kind = 'plain', disabled = false, accessibilityLabel }: ButtonProps) {
  const theme = useTheme();
  const background = kind === 'filled' ? theme.accent : kind === 'danger' ? theme.danger : 'transparent';
  const color = kind === 'plain' ? theme.muted : kind === 'filled' ? theme.onAccent : theme.background;
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={accessibilityLabel ?? label}
      disabled={disabled}
      hitSlop={6}
      onPress={onPress}
      style={({ pressed }) => [styles.button, { backgroundColor: background, opacity: disabled ? 0.4 : pressed ? 0.6 : 1 }]}
    >
      <Text style={[styles.label, { color }]}>{label}</Text>
    </Pressable>
  );
}

const styles = StyleSheet.create({
  button: { minHeight: 32, paddingHorizontal: 10, borderRadius: 8, justifyContent: 'center' },
  label: { fontSize: 14 },
});
