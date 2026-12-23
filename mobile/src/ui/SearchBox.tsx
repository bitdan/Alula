import { Search } from 'lucide-react-native';
import { StyleSheet, TextInput, View } from 'react-native';

import { useStrings } from '../i18n/strings';
import { useTheme } from './theme';

/** Uncontrolled, see Composer. */
export function SearchBox({ onChange }: { onChange: (text: string) => void }) {
  const theme = useTheme();
  const strings = useStrings();
  return (
    <View style={[styles.box, { backgroundColor: theme.surface }]}>
      <Search color={theme.muted} size={18} />
      <TextInput
        accessibilityLabel={strings.search}
        autoCapitalize="none"
        autoCorrect={false}
        onChangeText={onChange}
        placeholder={strings.search}
        placeholderTextColor={theme.muted}
        selectionColor={theme.accent}
        style={[styles.input, { color: theme.text }]}
      />
    </View>
  );
}

const styles = StyleSheet.create({
  box: { flex: 1, flexDirection: 'row', alignItems: 'center', gap: 8, minHeight: 48, borderRadius: 24, paddingHorizontal: 16 },
  input: { flex: 1, fontSize: 16, paddingVertical: 8 },
});
