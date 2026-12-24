import { Check, ChevronRight, type LucideIcon } from 'lucide-react-native';
import { Children, Fragment, type ReactNode } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';

import { useTheme } from './theme';

/** Rows on one rounded card, with a line between them. */
export function Group({ title, header, children }: { title?: string; header?: ReactNode; children: ReactNode }) {
  const theme = useTheme();
  const rows = Children.toArray(children);
  if (rows.length === 0 && !header) return null;
  return (
    <View>
      {header}
      {title !== undefined && (
        <Text accessibilityRole="header" style={[styles.groupTitle, { color: theme.muted }]}>
          {title}
        </Text>
      )}
      {rows.length > 0 && (
        <View style={[styles.group, { backgroundColor: theme.surface }]}>
          {rows.map((row, index) => (
            <Fragment key={index}>
              {index > 0 && <View style={[styles.line, { backgroundColor: theme.border }]} />}
              {row}
            </Fragment>
          ))}
        </View>
      )}
    </View>
  );
}

type GroupRowProps = {
  label: string;
  onPress: () => void;
  icon?: LucideIcon;
  iconColor?: string;
  note?: string;
  /** What is chosen now, before an arrow to where it can be changed. */
  value?: string;
  /** Makes the row one of several to choose from. */
  isChosen?: boolean;
  disabled?: boolean;
};

export function GroupRow({ label, onPress, icon: Icon, iconColor, note, value, isChosen, disabled = false }: GroupRowProps) {
  const theme = useTheme();
  const isChoice = isChosen !== undefined;
  // Not the note: it may say why this cannot be chosen.
  const fade = { opacity: disabled && !isChosen ? 0.45 : 1 };
  return (
    <Pressable
      accessibilityRole={isChoice ? 'radio' : 'button'}
      accessibilityState={isChoice ? { checked: isChosen, disabled } : { disabled }}
      disabled={disabled}
      onPress={onPress}
      style={({ pressed }) => [styles.row, pressed && { backgroundColor: theme.selected }]}
    >
      {Icon && <Icon color={iconColor ?? theme.text} size={20} style={fade} />}
      <View style={styles.text}>
        <Text style={[styles.label, fade, { color: theme.text }]}>{label}</Text>
        {note !== undefined && note !== '' && <Text style={[styles.note, { color: theme.muted }]}>{note}</Text>}
      </View>
      {value !== undefined && (
        <Text numberOfLines={1} style={[styles.value, fade, { color: theme.muted }]}>
          {value}
        </Text>
      )}
      {value !== undefined && <ChevronRight color={theme.muted} size={18} style={fade} />}
      {isChosen && <Check color={theme.text} size={20} />}
    </Pressable>
  );
}

const styles = StyleSheet.create({
  groupTitle: { fontSize: 13, paddingHorizontal: 14, paddingBottom: 6 },
  group: { borderRadius: 16, overflow: 'hidden' },
  line: { height: StyleSheet.hairlineWidth, marginLeft: 14 },
  row: { flexDirection: 'row', alignItems: 'center', gap: 12, minHeight: 52, paddingHorizontal: 14, paddingVertical: 10 },
  text: { flex: 1, gap: 2 },
  label: { fontSize: 16 },
  note: { fontSize: 13, lineHeight: 18 },
  value: { fontSize: 15, maxWidth: '50%' },
});
