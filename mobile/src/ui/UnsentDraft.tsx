import * as Clipboard from 'expo-clipboard';
import { useState } from 'react';
import { Alert, StyleSheet, Text, View } from 'react-native';

import { useStrings } from '../i18n/strings';
import type { Computer } from '../sync/computer';
import { Button } from './Button';
import { composeMessage } from './model';
import { useTheme } from './theme';

/** In place of the text box once the session has left the computer: nothing can be sent, but nothing is lost. */
export function UnsentDraft({ computer, sessionKey }: { computer: Computer; sessionKey: string }) {
  const theme = useTheme();
  const strings = useStrings();
  const [text, setText] = useState(() => {
    const draft = computer.getDraft(sessionKey);
    return composeMessage(draft.quotes, draft.text);
  });
  const copy = () => void Clipboard.setStringAsync(text).catch(() => Alert.alert(strings.copyFailed));
  const remove = () => {
    computer.setDraft(sessionKey, { text: '', quotes: [] });
    setText('');
  };
  return (
    <View style={[styles.container, { borderColor: theme.border }]}>
      <Text style={[styles.note, { color: theme.muted }]}>{strings.goneHint}</Text>
      {text !== '' && (
        <>
          <Text selectable numberOfLines={6} style={[styles.text, { color: theme.text }]}>
            {text}
          </Text>
          <View style={styles.buttons}>
            <Button kind="outline" label={strings.copyDraft} onPress={copy} />
            <Button label={strings.deleteDraft} onPress={remove} />
          </View>
        </>
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  container: { borderTopWidth: StyleSheet.hairlineWidth, padding: 14, gap: 8 },
  note: { fontSize: 13, lineHeight: 18 },
  text: { fontSize: 15, lineHeight: 22 },
  buttons: { flexDirection: 'row', gap: 8 },
});
