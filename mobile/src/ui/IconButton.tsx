import type { LucideIcon } from 'lucide-react-native';
import { Pressable, StyleSheet } from 'react-native';

import { useTheme } from './theme';

type IconButtonProps = { icon: LucideIcon; label: string; onPress: () => void; kind?: 'plain' | 'filled'; size?: number; disabled?: boolean; isSolid?: boolean };

export function IconButton({ icon: Icon, label, onPress, kind = 'plain', size = 40, disabled = false, isSolid = false }: IconButtonProps) {
  const theme = useTheme();
  const color = kind === 'filled' ? theme.onPrimary : theme.text;
  return (
    <Pressable
      accessibilityLabel={label}
      accessibilityRole="button"
      disabled={disabled}
      hitSlop={4}
      onPress={onPress}
      style={({ pressed }) => [
        styles.button,
        { width: size, height: size, borderRadius: size / 2, opacity: disabled ? 0.3 : pressed ? 0.6 : 1 },
        kind === 'filled' && { backgroundColor: theme.primary },
      ]}
    >
      <Icon color={color} fill={isSolid ? color : 'none'} size={Math.round(size * (isSolid ? 0.36 : 0.52))} />
    </Pressable>
  );
}

const styles = StyleSheet.create({ button: { alignItems: 'center', justifyContent: 'center' } });
