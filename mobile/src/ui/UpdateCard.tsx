import { StyleSheet, Text, View } from 'react-native';

import { useStrings, type Strings } from '../i18n/strings';
import type { Release } from '../update/manifest';
import type { Updater, UpdateState } from '../update/updater';
import { Button } from './Button';
import { useTheme } from './theme';
import { useUpdate } from './useUpdate';

type UpdateCardProps = {
  updater: Updater;
  /** Only a few lines, and it can be put off: it lies above something else. */
  isBrief?: boolean;
};

/** The newer version, and how far getting it is. Nothing when there is none. */
export function UpdateCard({ updater, isBrief = false }: UpdateCardProps) {
  const theme = useTheme();
  const strings = useStrings();
  const state = useUpdate(updater);
  const { release, step, received, problem, isHidden } = state;
  if (!release || (isBrief && isHidden)) return null;
  const notes = strings.language === 'zh' ? release.notes.zh : release.notes.en;
  const isDownloading = step === 'downloading';
  const share = Math.min(1, received / release.size);
  const status = statusOf(state, release, strings);
  return (
    <View style={[styles.card, { backgroundColor: theme.surface }]}>
      <Text accessibilityRole="header" style={[styles.title, { color: theme.text }]}>
        {strings.update.available(release.version)}
      </Text>
      {notes !== '' && (
        <Text numberOfLines={isBrief ? 4 : undefined} style={[styles.text, { color: theme.muted }]}>
          {notes}
        </Text>
      )}
      {isDownloading && (
        <View
          accessibilityRole="progressbar"
          accessibilityLabel={strings.update.downloading}
          accessibilityValue={{ min: 0, max: 100, now: Math.round(share * 100) }}
          style={[styles.track, { backgroundColor: theme.border }]}
        >
          <View style={[styles.bar, { backgroundColor: theme.accent, width: `${share * 100}%` }]} />
        </View>
      )}
      {status !== '' && (
        // Not read out while it counts up.
        <Text accessibilityLiveRegion={isDownloading ? 'none' : 'polite'} style={[styles.text, { color: problem && problem !== 'cancelled' ? theme.danger : theme.text }]}>
          {status}
        </Text>
      )}
      <View style={styles.buttons}>
        {step === 'offered' && <Button kind="filled" label={problem ? strings.retry : strings.update.download} onPress={() => void updater.startDownload()} />}
        {(isDownloading || step === 'checking') && <Button kind="outline" label={strings.cancel} onPress={updater.cancelDownload} />}
        {(step === 'ready' || step === 'installing') && <Button kind="filled" label={strings.update.install} onPress={() => void updater.install()} />}
        {step === 'asking' && <Button kind="filled" label={strings.update.allow} onPress={updater.allow} />}
        {isBrief && (step === 'offered' || step === 'ready' || step === 'asking') && <Button label={strings.update.later} onPress={updater.hide} />}
      </View>
    </View>
  );
}

function statusOf({ step, received, problem }: UpdateState, { size }: Release, strings: Strings): string {
  const { update } = strings;
  if (problem) return update.problems[problem];
  switch (step) {
    case 'offered':
      return update.size(megabytes(size));
    case 'downloading':
      return `${megabytes(received)} / ${megabytes(size)} MB`;
    case 'checking':
      return update.verifying;
    case 'ready':
      return update.ready;
    case 'asking':
      return update.asking;
    case 'installing':
      return update.installing;
  }
}

function megabytes(bytes: number): string {
  return (bytes / 1_000_000).toFixed(1);
}

const styles = StyleSheet.create({
  card: { borderRadius: 16, padding: 14, gap: 8 },
  title: { fontSize: 16, fontWeight: '600' },
  text: { fontSize: 14, lineHeight: 20 },
  track: { height: 6, borderRadius: 3, overflow: 'hidden' },
  bar: { height: 6, borderRadius: 3 },
  buttons: { flexDirection: 'row', flexWrap: 'wrap', alignItems: 'center', gap: 8 },
});
