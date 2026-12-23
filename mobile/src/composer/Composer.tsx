import { ArrowUp, ChevronDown, ShieldAlert, Square } from 'lucide-react-native';
import { useRef, useState } from 'react';
import { Alert, Pressable, StyleSheet, Text, TextInput, View, type TextInputInstance } from 'react-native';

import { useStrings } from '../i18n/strings';
import type { ActionResult, Computer, LocalSession } from '../sync/computer';
import { Button } from '../ui/Button';
import { IconButton } from '../ui/IconButton';
import { composeMessage, nameOfMode } from '../ui/model';
import { useTheme } from '../ui/theme';
import { useComputer } from '../ui/useComputer';
import { submitBehaviorFor } from './keyPolicy';
import { useKeyboardMode } from './useKeyboardMode';

type ComposerProps = {
  computer: Computer;
  session: LocalSession;
  quotes: readonly string[];
  onQuotesChange: (quotes: readonly string[]) => void;
  /** Agent, model, effort and permissions. */
  onSettings: () => void;
};

/**
 * The text box is uncontrolled: JavaScript reads what is typed but never writes it back, so a slow
 * frame or an input method can never move the cursor. The only write is emptying it after sending.
 * Quotes are cards above the box for the same reason. One line high until it is used. Mount with `key={session.key}`.
 */
export function Composer({ computer, session, quotes, onQuotesChange, onSettings }: ComposerProps) {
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
  const isExpanded = isFocused || canSend;
  const agent = strings.agents[session.agent] ?? session.agent;
  const modeName = nameOfMode(session) ?? (session.fullAuto ? strings.fullAuto : strings.mode);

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

  const buttons = (
    <View style={styles.buttons}>
      {isBusy && canSend && session.canSteer && <Button kind="outline" label={strings.steer} onPress={() => send('now')} />}
      {isBusy && canSend && <Button kind="filled" label={strings.enqueue} onPress={() => send('queue')} />}
      {isBusy && (
        <IconButton icon={Square} isSolid kind="filled" label={strings.stop} disabled={!isOnline} onPress={() => void report(computer.stopTurn(session.key))} />
      )}
      {!isBusy && <IconButton icon={ArrowUp} kind="filled" label={strings.send} disabled={!canSend} onPress={() => send('queue')} />}
    </View>
  );

  if (isReadOnly) return <Text style={[styles.readOnly, { color: theme.muted, borderColor: theme.border }]}>{strings.readOnly}</Text>;
  return (
    <View style={[styles.container, { backgroundColor: theme.background }]}>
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
      <View style={[styles.box, { borderColor: theme.border, backgroundColor: theme.surface }]}>
        <View style={styles.line}>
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
          {!isExpanded && buttons}
        </View>
        {isExpanded && (
          <View style={styles.line}>
            <Pressable
              accessibilityLabel={`${strings.sessionSettings}: ${[agent, session.model, session.effort, modeName].filter(Boolean).join(', ')}`}
              accessibilityRole="button"
              hitSlop={4}
              onPress={onSettings}
              style={({ pressed }) => [styles.pill, { backgroundColor: theme.card, opacity: pressed ? 0.6 : 1 }]}
            >
              {session.fullAuto && <ShieldAlert color={theme.warning} size={16} />}
              <Text numberOfLines={1} style={[styles.pillText, { color: theme.text }]}>
                {session.model || agent}
                {session.effort !== '' && <Text style={{ color: theme.muted }}> {session.effort}</Text>}
              </Text>
              <ChevronDown color={theme.muted} size={16} />
            </Pressable>
            {buttons}
          </View>
        )}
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
  container: { paddingHorizontal: 12, paddingVertical: 8, gap: 6 },
  readOnly: { borderTopWidth: StyleSheet.hairlineWidth, padding: 14, fontSize: 14, textAlign: 'center' },
  queue: { flexDirection: 'row', alignItems: 'center', gap: 8 },
  queueText: { flex: 1 },
  box: { borderWidth: 1, borderRadius: 26, padding: 5, gap: 4 },
  line: { flexDirection: 'row', alignItems: 'center', gap: 6 },
  pill: { flexDirection: 'row', alignItems: 'center', gap: 5, flexShrink: 1, minHeight: 36, borderRadius: 18, paddingHorizontal: 12, marginLeft: 3 },
  pillText: { flexShrink: 1, fontSize: 14 },
  buttons: { flexDirection: 'row', alignItems: 'center', gap: 6, marginLeft: 'auto' },
  input: { flex: 1, minHeight: 40, maxHeight: 180, paddingHorizontal: 12, paddingVertical: 8, fontSize: 16, lineHeight: 22 },
  hint: { fontSize: 12, lineHeight: 17, paddingHorizontal: 4 },
  quote: { flexDirection: 'row', alignItems: 'center', borderLeftWidth: 3, borderRadius: 6, paddingLeft: 10 },
  quoteText: { flex: 1, fontSize: 13, lineHeight: 18, paddingVertical: 4 },
});
