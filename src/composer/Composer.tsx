import { useRef, useState } from 'react';
import { Platform, Pressable, StyleSheet, Text, TextInput, View, type TextInputInstance, type TextStyle } from 'react-native';

import type { Session } from '../data/types';
import { chatStore } from '../store/useChatStore';
import { Button } from '../ui/Button';
import { useTheme } from '../ui/theme';
import { submitBehaviorFor, webKeyAction, type WebKey } from './keyPolicy';
import { useKeyboardMode } from './useKeyboardMode';

/**
 * The text box is uncontrolled: JavaScript reads what is typed but never writes it back, so a slow
 * frame or an input method can never move the cursor. The only write is emptying it after sending.
 * Quotes are cards above the box for the same reason. Mount with `key={session.id}`.
 */
export function Composer({ session, onSent }: { session: Session; onSent: () => void }) {
  const theme = useTheme();
  const input = useRef<TextInputInstance>(null);
  const [initialDraft] = useState(() => chatStore.getDraft(session.id));
  const [hasText, setHasText] = useState(initialDraft.trim() !== '');
  const [focused, setFocused] = useState(false);
  const keyboard = useKeyboardMode(focused);
  const isRunning = session.status === 'running';
  const canSend = hasText || session.quotes.length > 0;

  const changeDraft = (text: string) => {
    chatStore.setDraft(session.id, text);
    setHasText(text.trim() !== '');
  };
  const send = () => {
    if (!chatStore.send(session.id, chatStore.getDraft(session.id))) return;
    input.current?.clear();
    setHasText(false);
    // A queued message is not in the conversation yet, so there is nothing to go and see.
    if (!isRunning) onSent();
  };

  return (
    <View style={[styles.container, { borderColor: theme.border, backgroundColor: theme.background }]}>
      {session.queue.length > 0 && (
        <Text style={[styles.hint, { color: theme.muted }]}>排队 {session.queue.length} 条，这次回答结束后发出</Text>
      )}
      {session.quotes.map((quote, index) => (
        <View key={index} style={[styles.quote, { borderColor: theme.accent, backgroundColor: theme.card }]}>
          <Text numberOfLines={2} style={[styles.quoteText, { color: theme.muted }]}>
            {quote}
          </Text>
          <Button label="✕" accessibilityLabel="移除引用" onPress={() => chatStore.removeQuote(session.id, index)} />
        </View>
      ))}
      <View style={[styles.box, { borderColor: focused ? theme.accent : theme.border, backgroundColor: theme.card }]}>
        <TextInput
          ref={input}
          accessibilityLabel="消息"
          defaultValue={initialDraft}
          multiline
          placeholder="继续提问…"
          placeholderTextColor={theme.muted}
          selectionColor={theme.accent}
          submitBehavior={submitBehaviorFor(keyboard.mode)}
          onBlur={() => setFocused(false)}
          onChangeText={changeDraft}
          onFocus={() => setFocused(true)}
          onSubmitEditing={Platform.OS === 'web' ? undefined : send}
          onKeyPress={
            Platform.OS === 'web'
              ? (event) => {
                  const action = webKeyAction(event.nativeEvent as unknown as WebKey, matchMedia('(hover: none)').matches);
                  if (!action) return;
                  event.preventDefault();
                  if (action === 'send') send();
                  else chatStore.stop(session.id);
                }
              : undefined
          }
          style={[styles.input, webInputStyle, { color: theme.text }]}
        />
        {isRunning && <Button kind="danger" label="停止" onPress={() => chatStore.stop(session.id)} />}
        {(!isRunning || canSend) && <Button kind="filled" label={isRunning ? '排队' : '发送'} disabled={!canSend} onPress={send} />}
      </View>
      {Platform.OS !== 'web' && focused && (
        <Pressable accessibilityRole="button" onPress={keyboard.cycle}>
          <Text style={[styles.hint, { color: theme.muted }]}>
            {keyboard.mode === 'hardware' ? '外接键盘：回车发送' : '屏幕键盘：回车换行'}
            {keyboard.isManual ? '（手动）' : '（自动）'} · 点这里切换
          </Text>
        </Pressable>
      )}
    </View>
  );
}

// react-native-web renders a <textarea>, which only grows with its text through this CSS property.
const webInputStyle = (Platform.OS === 'web' ? { fieldSizing: 'content', outlineStyle: 'none' } : null) as TextStyle | null;

const styles = StyleSheet.create({
  container: { borderTopWidth: StyleSheet.hairlineWidth, paddingHorizontal: 12, paddingVertical: 8, gap: 6 },
  box: { flexDirection: 'row', alignItems: 'flex-end', borderWidth: 1, borderRadius: 14, padding: 6, gap: 4 },
  input: { flex: 1, minHeight: 32, maxHeight: 180, paddingHorizontal: 8, paddingVertical: 5, fontSize: 16, lineHeight: 22 },
  hint: { fontSize: 12, paddingHorizontal: 4 },
  quote: { flexDirection: 'row', alignItems: 'center', borderLeftWidth: 3, borderRadius: 6, paddingLeft: 10 },
  quoteText: { flex: 1, fontSize: 13, lineHeight: 18, paddingVertical: 4 },
});
