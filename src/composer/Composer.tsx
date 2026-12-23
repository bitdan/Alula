import { useRef, useState } from 'react';
import { Alert, Pressable, StyleSheet, Text, TextInput, View, type TextInputInstance } from 'react-native';

import { useStrings } from '../i18n/strings';
import type { ActionResult, Computer, LocalSession } from '../sync/computer';
import { Button } from '../ui/Button';
import { composeMessage } from '../ui/model';
import { useTheme } from '../ui/theme';
import { useComputer } from '../ui/useComputer';
import { submitBehaviorFor } from './keyPolicy';
import { useKeyboardMode } from './useKeyboardMode';

type ComposerProps = {
  computer: Computer;
  session: LocalSession;
  quotes: readonly string[];
  onQuotesChange: (quotes: readonly string[]) => void;
};

/**
 * The text box is uncontrolled: JavaScript reads what is typed but never writes it back, so a slow
 * frame or an input method can never move the cursor. The only write is emptying it after sending.
 * Quotes are cards above the box for the same reason. Mount with `key={session.key}`.
 */
export function Composer({ computer, session, quotes, onQuotesChange }: ComposerProps) {
  const theme = useTheme();
  const strings = useStrings();
  const input = useRef<TextInputInstance>(null);
  const [initialDraft] = useState(() => computer.getDraft(session.key).text);
  const [hasText, setHasText] = useState(initialDraft.trim() !== '');
  const [isFocused, setIsFocused] = useState(false);
  const keyboard = useKeyboardMode(isFocused);
  const isReadOnly = useComputer(computer, (state) => state.access === 'read');
  const isOnline = useComputer(computer, (state) => state.status === 'online');
  const isBusy = ['running', 'asking', 'preparing'].includes(session.state);
  const canSend = hasText || quotes.length > 0;

  const send = (when: 'queue' | 'now') => {
    const text = composeMessage(quotes, computer.getDraft(session.key).text);
    if (!text) return;
    computer.sendMessage(session.key, text, when);
    computer.setDraft(session.key, { text: '' });
    onQuotesChange([]);
    input.current?.clear();
    setHasText(false);
  };
  const report = async (action: Promise<ActionResult>) => {
    const result = await action;
    if (result !== 'ok') Alert.alert(strings.errors[result]);
  };

  if (isReadOnly) return <Text style={[styles.readOnly, { color: theme.muted, borderColor: theme.border }]}>{strings.readOnly}</Text>;
  return (
    <View style={[styles.container, { borderColor: theme.border, backgroundColor: theme.background }]}>
      {session.queue.length > 0 && (
        <View style={styles.queue}>
          <View style={styles.queueText}>
            <Text style={[styles.hint, { color: session.held ? theme.danger : theme.muted }]}>
              {session.held ? strings.held(session.queue.length) : strings.queued(session.queue.length)}
            </Text>
            <Text numberOfLines={1} style={[styles.hint, { color: theme.muted }]}>
              {session.queue[0]?.text}
            </Text>
          </View>
          {session.held && (
            <Button
              kind="outline"
              label={strings.sendNext}
              disabled={!isOnline}
              onPress={() => void report(computer.sendNextQueued(session.key))}
            />
          )}
        </View>
      )}
      {quotes.map((quote, index) => (
        <View key={index} style={[styles.quote, { borderColor: theme.accent, backgroundColor: theme.card }]}>
          <Text numberOfLines={2} style={[styles.quoteText, { color: theme.muted }]}>
            {quote}
          </Text>
          <Button
            label="✕"
            accessibilityLabel={strings.removeQuote}
            onPress={() => onQuotesChange(quotes.filter((_, other) => other !== index))}
          />
        </View>
      ))}
      <View style={[styles.box, { borderColor: isFocused ? theme.accent : theme.border, backgroundColor: theme.card }]}>
        <TextInput
          ref={input}
          accessibilityLabel={strings.messageLabel}
          defaultValue={initialDraft}
          multiline
          placeholder={strings.placeholder}
          placeholderTextColor={theme.muted}
          selectionColor={theme.accent}
          submitBehavior={submitBehaviorFor(keyboard.mode)}
          onBlur={() => setIsFocused(false)}
          onChangeText={(text) => {
            computer.setDraft(session.key, { text });
            setHasText(text.trim() !== '');
          }}
          onFocus={() => setIsFocused(true)}
          onSubmitEditing={() => send('queue')}
          style={[styles.input, { color: theme.text }]}
        />
        <View style={styles.buttons}>
          {isBusy && (
            <Button
              kind="danger"
              label={strings.stop}
              disabled={!isOnline}
              onPress={() => void report(computer.stopTurn(session.key))}
            />
          )}
          {isBusy && canSend && session.canSteer && <Button kind="outline" label={strings.steer} onPress={() => send('now')} />}
          {(!isBusy || canSend) && (
            <Button kind="filled" label={isBusy ? strings.enqueue : strings.send} disabled={!canSend} onPress={() => send('queue')} />
          )}
        </View>
      </View>
      {isFocused && keyboard.isExternal && (
        <Pressable accessibilityRole="button" onPress={keyboard.toggle}>
          <Text style={[styles.hint, { color: theme.muted }]}>
            {keyboard.mode === 'hardware' ? strings.returnSends : strings.returnBreaks} · {strings.switchReturn}
          </Text>
        </Pressable>
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  container: { borderTopWidth: StyleSheet.hairlineWidth, paddingHorizontal: 12, paddingVertical: 8, gap: 6 },
  readOnly: { borderTopWidth: StyleSheet.hairlineWidth, padding: 14, fontSize: 14, textAlign: 'center' },
  queue: { flexDirection: 'row', alignItems: 'center', gap: 8 },
  queueText: { flex: 1 },
  // The buttons move below the text when there is no room for both.
  box: { flexDirection: 'row', flexWrap: 'wrap', alignItems: 'flex-end', borderWidth: 1, borderRadius: 14, padding: 6, gap: 4 },
  buttons: { flexDirection: 'row', gap: 4, marginLeft: 'auto' },
  input: { flex: 1, minWidth: 180, minHeight: 36, maxHeight: 180, paddingHorizontal: 8, paddingVertical: 7, fontSize: 16, lineHeight: 22 },
  hint: { fontSize: 12, lineHeight: 17, paddingHorizontal: 4 },
  quote: { flexDirection: 'row', alignItems: 'center', borderLeftWidth: 3, borderRadius: 6, paddingLeft: 10 },
  quoteText: { flex: 1, fontSize: 13, lineHeight: 18, paddingVertical: 4 },
});
