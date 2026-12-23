import { ChevronLeft } from 'lucide-react-native';
import type { ReactNode } from 'react';
import { Modal, Pressable, StyleSheet, Text, View } from 'react-native';
import { KeyboardAvoidingView } from 'react-native-keyboard-controller';
import Animated, { SlideInDown } from 'react-native-reanimated';
import { SafeAreaProvider, SafeAreaView } from 'react-native-safe-area-context';

import { useStrings } from '../i18n/strings';
import { useTheme } from './theme';

type BottomSheetProps = {
  title: string;
  /** On a page that was reached from another one in the same sheet. */
  onBack?: (() => void) | undefined;
  onClose: () => void;
  /** `strings.done` when absent. */
  closeLabel?: string;
  children: ReactNode;
};

/** Comes up from the bottom and leaves the app visible behind it. Render it only while it is open. */
export function BottomSheet({ title, onBack, onClose, closeLabel, children }: BottomSheetProps) {
  const theme = useTheme();
  const strings = useStrings();
  return (
    <Modal animationType="fade" transparent visible statusBarTranslucent navigationBarTranslucent onRequestClose={onBack ?? onClose}>
      <SafeAreaProvider>
        <KeyboardAvoidingView behavior="padding" style={styles.fill}>
          <Pressable accessibilityLabel={strings.close} accessibilityRole="button" onPress={onClose} style={[StyleSheet.absoluteFill, styles.backdrop]} />
          <SafeAreaView edges={['top']} pointerEvents="box-none" style={styles.area}>
            <Animated.View accessibilityViewIsModal entering={SlideInDown.duration(220)} style={[styles.sheet, { backgroundColor: theme.grouped }]}>
              <SafeAreaView edges={['bottom']} style={styles.content}>
                <View style={styles.header}>
                  <View style={styles.side}>
                    {onBack && (
                      <Pressable accessibilityLabel={strings.back} accessibilityRole="button" hitSlop={10} onPress={onBack}>
                        <ChevronLeft color={theme.text} size={24} />
                      </Pressable>
                    )}
                  </View>
                  <Text accessibilityRole="header" numberOfLines={1} style={[styles.title, { color: theme.text }]}>
                    {title}
                  </Text>
                  <Pressable accessibilityRole="button" hitSlop={10} onPress={onClose} style={[styles.side, styles.end]}>
                    <Text style={[styles.done, { color: theme.text }]}>{closeLabel ?? strings.done}</Text>
                  </Pressable>
                </View>
                {children}
              </SafeAreaView>
            </Animated.View>
          </SafeAreaView>
        </KeyboardAvoidingView>
      </SafeAreaProvider>
    </Modal>
  );
}

const styles = StyleSheet.create({
  fill: { flex: 1 },
  backdrop: { backgroundColor: 'rgba(0, 0, 0, 0.35)' },
  area: { flex: 1, justifyContent: 'flex-end', alignItems: 'center', paddingTop: 24 },
  sheet: { width: '100%', maxWidth: 560, flexShrink: 1, borderTopLeftRadius: 22, borderTopRightRadius: 22, overflow: 'hidden' },
  content: { flexShrink: 1 },
  header: { flexDirection: 'row', alignItems: 'center', minHeight: 56, paddingHorizontal: 18 },
  side: { minWidth: 56 },
  end: { alignItems: 'flex-end' },
  title: { flex: 1, fontSize: 17, fontWeight: '600', textAlign: 'center' },
  done: { fontSize: 16, fontWeight: '500' },
});
