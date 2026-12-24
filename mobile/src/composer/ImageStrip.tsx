import { X } from 'lucide-react-native';
import { ActivityIndicator, Image, Pressable, ScrollView, StyleSheet, View } from 'react-native';

import { useStrings } from '../i18n/strings';
import type { LocalImage } from '../sync/images';
import { useTheme } from '../ui/theme';

type ImageStripProps = {
  images: readonly LocalImage[];
  /** More are being made ready. */
  isAdding?: boolean;
  /** Absent when they cannot be taken away any more. */
  onRemove?: (id: string) => void;
};

/** Small copies of the pictures that go with a message. */
export function ImageStrip({ images, isAdding = false, onRemove }: ImageStripProps) {
  const theme = useTheme();
  const strings = useStrings();
  if (images.length === 0 && !isAdding) return null;
  return (
    <ScrollView horizontal keyboardShouldPersistTaps="handled" showsHorizontalScrollIndicator={false} style={styles.strip} contentContainerStyle={styles.content}>
      {images.map(({ id, thumbnail }, index) => (
        <View key={id}>
          <Image accessibilityLabel={strings.image(index + 1)} source={{ uri: thumbnail }} style={[styles.image, { backgroundColor: theme.card }]} />
          {onRemove && (
            <Pressable
              accessibilityLabel={strings.removeImage(index + 1)}
              accessibilityRole="button"
              hitSlop={10}
              onPress={() => onRemove(id)}
              style={[styles.remove, { backgroundColor: theme.primary }]}
            >
              <X color={theme.onPrimary} size={14} />
            </Pressable>
          )}
        </View>
      ))}
      {isAdding && (
        <View style={[styles.image, styles.adding, { backgroundColor: theme.card }]}>
          <ActivityIndicator accessibilityLabel={strings.addingImages} color={theme.muted} />
        </View>
      )}
    </ScrollView>
  );
}

const styles = StyleSheet.create({
  strip: { flexGrow: 0, maxWidth: '100%' },
  content: { gap: 8, padding: 4 },
  image: { width: 64, height: 64, borderRadius: 10 },
  adding: { alignItems: 'center', justifyContent: 'center' },
  remove: { position: 'absolute', top: 3, right: 3, width: 22, height: 22, borderRadius: 11, alignItems: 'center', justifyContent: 'center' },
});
