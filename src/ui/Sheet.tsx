import type { ReactNode } from 'react';
import { Modal, StyleSheet, Text, View } from 'react-native';
import { SafeAreaProvider, SafeAreaView } from 'react-native-safe-area-context';

import { useStrings } from '../i18n/strings';
import { Button } from './Button';
import { useTheme } from './theme';

type SheetProps = { title: string; actions?: ReactNode; onClose: () => void; children: ReactNode };

/** A full screen above the app. Render it only while it is open. */
export function Sheet({ title, actions, onClose, children }: SheetProps) {
  const theme = useTheme();
  const strings = useStrings();
  return (
    <Modal animationType="slide" visible statusBarTranslucent navigationBarTranslucent onRequestClose={onClose}>
      <SafeAreaProvider>
        <SafeAreaView style={[styles.container, { backgroundColor: theme.background }]}>
          <View style={[styles.header, { borderColor: theme.border }]}>
            <Text numberOfLines={1} style={[styles.title, { color: theme.text }]}>
              {title}
            </Text>
            {actions}
            <Button label={strings.close} onPress={onClose} />
          </View>
          {children}
        </SafeAreaView>
      </SafeAreaProvider>
    </Modal>
  );
}

const styles = StyleSheet.create({
  container: { flex: 1 },
  header: { flexDirection: 'row', alignItems: 'center', borderBottomWidth: StyleSheet.hairlineWidth, padding: 12, gap: 4 },
  title: { flex: 1, fontSize: 17, fontWeight: '600' },
});
