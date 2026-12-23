import { Pressable, StyleSheet, Text } from 'react-native';

import { useTheme } from './theme';

type ButtonProps = {
  label: string;
  onPress: () => void;
  kind?: 'plain' | 'outline' | 'filled' | 'danger';
  disabled?: boolean;
  accessibilityLabel?: string;
};

export function Button({ label, onPress, kind = 'plain', disabled = false, accessibilityLabel }: ButtonProps) {
  const theme = useTheme();
  const background = kind === 'filled' ? theme.primary : kind === 'danger' ? theme.danger : 'transparent';
  const color = { plain: theme.muted, outline: theme.text, filled: theme.onPrimary, danger: theme.background }[kind];
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={accessibilityLabel ?? label}
      disabled={disabled}
      hitSlop={6}
      onPress={onPress}
      style={({ pressed }) => [
        styles.button,
        kind === 'outline' && { borderWidth: 1, borderColor: theme.border },
        { backgroundColor: background, opacity: disabled ? 0.4 : pressed ? 0.6 : 1 },
      ]}
    >
      <Text style={[styles.label, { color }]}>{label}</Text>
    </Pressable>
  );
}

const styles = StyleSheet.create({
  button: { minHeight: 40, paddingHorizontal: 14, borderRadius: 20, alignItems: 'center', justifyContent: 'center' },
  label: { fontSize: 14, fontWeight: '500' },
});
