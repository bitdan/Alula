import { useEffect, useRef, useState } from 'react';
import { Alert, Pressable, StyleSheet, Text, TextInput, View, type TextInputInstance } from 'react-native';

import { useStrings, type Strings } from '../i18n/strings';
import { MarkdownView } from '../markdown/MarkdownView';
import type { Card, CardAnswer, Decision } from '../protocol/types';
import { isPlainRefusal, type Computer } from '../sync/computer';
import { Button } from './Button';
import { Diff } from './Diff';
import { useKept } from './kept';
import { isAnswered, toggleOption, writeAnswer, type QuestionAnswer } from './model';
import { MONOSPACE, useTheme } from './theme';
import { useComputer } from './useComputer';

type CardProps = { computer: Computer; sessionKey: string; card: Card };

/** Something the agent waits for. Leaves the conversation once the computer says it is settled. */
export function CardView({ computer, sessionKey, card }: CardProps) {
  const theme = useTheme();
  const strings = useStrings();
  const isAnsweredAlready = useComputer(computer, (state) => state.answeredCards.has(card.id));
  const canOperate = useComputer(computer, (state) => state.access !== 'read' && state.status === 'online');

  const cardKey = `${sessionKey}/${JSON.stringify(card)}`;
  const [isSentBack, setIsSentBack] = useKept(`sentBack/${cardKey}`, false);

  const answer = async (value: CardAnswer) => {
    const result = await computer.answerCard(sessionKey, card.id, value);
    if (result !== 'ok') Alert.alert(strings.errors[result]);
    else if (isPlainRefusal(value)) setIsSentBack(true);
  };
  const isReader = useComputer(computer, (state) => state.access === 'read');
  const disabled = isAnsweredAlready || !canOperate;

  return (
    <View style={[styles.card, { borderColor: theme.accent, backgroundColor: theme.card }, isAnsweredAlready && styles.settled]}>
      <Text accessibilityRole="header" style={[styles.title, { color: theme.text }]}>
        {strings.cards[card.kind]}
      </Text>
      <CardBody card={card} />
      {card.kind === 'question' && <Questions card={card} cardKey={cardKey} disabled={disabled} onAnswer={answer} />}
      {card.kind === 'plan' && isSentBack && !isAnsweredAlready && (
        <Text accessibilityLiveRegion="polite" style={[styles.note, { color: theme.accent }]}>
          {strings.planStillWaiting}
        </Text>
      )}
      {card.kind === 'plan' && <PlanButtons card={card} cardKey={cardKey} disabled={disabled} onAnswer={answer} />}
      {'decisions' in card && card.kind !== 'plan' && !(card.kind === 'setup' && isReader) && (
        <View style={styles.buttons}>
          {card.decisions.map((decision) => (
            <Button
              key={decision}
              kind={decision === 'allow' ? 'filled' : 'outline'}
              label={labelFor(decision, card.remember, strings)}
              disabled={disabled}
              onPress={() => void answer({ decision })}
            />
          ))}
        </View>
      )}
    </View>
  );
}

function labelFor(decision: Decision, remember: 'session' | 'always' | null, strings: Strings): string {
  if (decision === 'allow_remember') return remember === 'always' ? strings.allowAlways : strings.allowSession;
  return { allow: strings.allow, deny: strings.deny, cancel: strings.cancelTurn }[decision];
}

function CardBody({ card }: { card: Card }) {
  const theme = useTheme();
  const strings = useStrings();
  const muted = [styles.note, { color: theme.muted }];
  const code = [styles.code, { color: theme.text, backgroundColor: theme.codeBackground }];
  switch (card.kind) {
    case 'command':
      return (
        <>
          {card.reason !== '' && <Text style={[styles.text, { color: theme.text }]}>{card.reason}</Text>}
          <Text selectable style={code}>
            {card.command}
          </Text>
          {card.folder !== '' && (
            <Text style={muted}>
              {strings.folder}: {card.folder}
            </Text>
          )}
        </>
      );
    case 'files':
      return (
        <>
          {card.reason !== '' && <Text style={[styles.text, { color: theme.text }]}>{card.reason}</Text>}
          {card.files.map((file, index) => (
            <View key={index} style={styles.file}>
              <Text selectable style={[styles.path, { color: theme.text }]}>
                {strings.changes[file.change]} {file.path}
              </Text>
              {file.diff !== '' && <Diff text={file.diff} />}
              {file.cut !== null && <Text style={[styles.note, { color: theme.danger }]}>{strings.diffCut}</Text>}
            </View>
          ))}
        </>
      );
    case 'permissions':
      return (
        <>
          {card.reason !== '' && <Text style={[styles.text, { color: theme.text }]}>{card.reason}</Text>}
          {card.permissions.map((permission, index) => (
            <Text key={index} selectable style={[styles.path, { color: theme.text }]}>
              • {strings.permissionKinds[permission.kind] ?? permission.kind} {permission.path ?? ''}
            </Text>
          ))}
        </>
      );
    case 'tool':
      return (
        <>
          <Text style={[styles.text, { color: theme.text }]}>{card.name}</Text>
          {card.detail !== '' && (
            <Text selectable style={code}>
              {card.detail}
            </Text>
          )}
        </>
      );
    case 'delegation':
      return (
        <>
          <Text style={[styles.text, { color: theme.text }]}>{card.title}</Text>
          <Text selectable style={[styles.text, { color: theme.text }]}>
            {card.text}
          </Text>
          <Text style={muted}>{[card.folder, card.worktree ? strings.newWorktree : '', card.mode].filter(Boolean).join(' · ')}</Text>
        </>
      );
    case 'setup':
      return (
        <>
          <Text style={muted}>{strings.setupHint}</Text>
          <Text selectable style={code}>
            {card.command}
          </Text>
          <Text selectable style={muted}>
            {strings.folder}: {card.folder === '.' ? strings.worktreeRoot : card.folder}
          </Text>
          <Text selectable style={muted}>
            {strings.setupRepo}: {card.repo}
          </Text>
          {card.env.length > 0 && (
            <>
              <Text style={muted}>{strings.setupEnv}</Text>
              <Text selectable style={code}>
                {card.env.join('\n')}
              </Text>
            </>
          )}
        </>
      );
    case 'plan':
      return <MarkdownView source={card.text} selectable />;
    case 'computer':
      return <Text style={[styles.text, { color: theme.text }]}>{card.text || strings.onComputer}</Text>;
    case 'question':
      return null;
  }
}

type AnswerProps<Kind extends Card['kind']> = {
  card: Extract<Card, { kind: Kind }>;
  /** Made of the card's content too: a computer that restarted may use the same id for another card. */
  cardKey: string;
  disabled: boolean;
  onAnswer: (answer: CardAnswer) => Promise<void>;
};

function PlanButtons({ card, cardKey, disabled, onAnswer }: AnswerProps<'plan'>) {
  const theme = useTheme();
  const strings = useStrings();
  const [feedback, setFeedback] = useKept(`feedback/${cardKey}`, '');
  const labels = {
    allow: strings.approvePlan,
    allow_remember: strings.approvePlanAndEdits,
    deny: strings.rejectPlan,
    cancel: strings.cancelTurn,
  };
  return (
    <>
      {card.decisions.includes('deny') && (
        <TextInput
          accessibilityLabel={strings.feedback}
          defaultValue={feedback}
          multiline
          onChangeText={setFeedback}
          placeholder={strings.feedback}
          placeholderTextColor={theme.muted}
          style={[styles.input, { color: theme.text, borderColor: theme.border, backgroundColor: theme.background }]}
        />
      )}
      <View style={styles.buttons}>
        {card.decisions.map((decision) => (
          <Button
            key={decision}
            kind={decision === 'allow' ? 'filled' : 'outline'}
            label={labels[decision]}
            disabled={disabled}
            onPress={() =>
              void onAnswer(decision === 'deny' && feedback.trim() ? { decision, feedback: feedback.trim() } : { decision })
            }
          />
        ))}
      </View>
    </>
  );
}

const NO_ANSWER: QuestionAnswer = { options: [], text: '' };

function Questions({ card, cardKey, disabled, onAnswer }: AnswerProps<'question'>) {
  const theme = useTheme();
  const strings = useStrings();
  const [answers, setAnswers] = useKept<readonly QuestionAnswer[]>(
    `answers/${cardKey}`,
    card.questions.map(() => NO_ANSWER),
  );
  const change = (index: number, answer: QuestionAnswer) => setAnswers(answers.map((old, other) => (other === index ? answer : old)));
  return (
    <>
      {card.questions.map((question, index) => {
        const answer = answers[index] ?? NO_ANSWER;
        return (
          <View key={index} style={styles.question}>
            {question.header !== '' && <Text style={[styles.note, { color: theme.muted }]}>{question.header}</Text>}
            <Text style={[styles.text, styles.strong, { color: theme.text }]}>{question.question}</Text>
            {question.multi && <Text style={[styles.note, { color: theme.muted }]}>{strings.multiHint}</Text>}
            {question.options.map((option, optionIndex) => {
              const isChosen = answer.options.includes(optionIndex);
              return (
                <Pressable
                  key={optionIndex}
                  accessibilityRole={question.multi ? 'checkbox' : 'radio'}
                  accessibilityState={{ checked: isChosen, disabled }}
                  disabled={disabled}
                  onPress={() => change(index, toggleOption(answer, optionIndex, question.multi))}
                  style={[
                    styles.option,
                    { borderColor: isChosen ? theme.accent : theme.border, backgroundColor: isChosen ? theme.selected : theme.background },
                  ]}
                >
                  <Text style={{ color: isChosen ? theme.accent : theme.muted }}>{markFor(question.multi, isChosen)}</Text>
                  <View style={styles.optionText}>
                    <Text style={[styles.text, { color: theme.text }]}>{option.label}</Text>
                    {option.description !== '' && <Text style={[styles.note, { color: theme.muted }]}>{option.description}</Text>}
                  </View>
                </Pressable>
              );
            })}
            {(question.other || question.options.length === 0) && (
              <OwnAnswer
                text={answer.text}
                disabled={disabled}
                onChange={(text) => change(index, writeAnswer(answer, text, question.multi))}
              />
            )}
          </View>
        );
      })}
      <View style={styles.buttons}>
        <Button
          kind="filled"
          label={strings.submit}
          disabled={disabled || !answers.every(isAnswered)}
          onPress={() => void onAnswer({ answers: answers.map((answer) => ({ options: answer.options, text: answer.text.trim() })) })}
        />
        <Button kind="outline" label={strings.skip} disabled={disabled} onPress={() => void onAnswer({ skip: true })} />
      </View>
    </>
  );
}

function markFor(multi: boolean, isChosen: boolean): string {
  if (multi) return isChosen ? '☑' : '☐';
  return isChosen ? '◉' : '○';
}

type OwnAnswerProps = { text: string; disabled: boolean; onChange: (text: string) => void };

function OwnAnswer({ text, disabled, onChange }: OwnAnswerProps) {
  const theme = useTheme();
  const strings = useStrings();
  const input = useRef<TextInputInstance>(null);
  const [initial] = useState(text);
  // Choosing an option instead empties the box. Otherwise it is never written to, see Composer.
  useEffect(() => {
    if (text === '') input.current?.clear();
  }, [text]);
  return (
    <TextInput
      ref={input}
      accessibilityLabel={strings.ownAnswer}
      defaultValue={initial}
      editable={!disabled}
      multiline
      onChangeText={onChange}
      placeholder={strings.ownAnswer}
      placeholderTextColor={theme.muted}
      style={[styles.input, { color: theme.text, borderColor: theme.border, backgroundColor: theme.background }]}
    />
  );
}

const styles = StyleSheet.create({
  card: { borderWidth: 1, borderRadius: 12, padding: 12, gap: 10 },
  settled: { opacity: 0.5 },
  title: { fontSize: 15, fontWeight: '700' },
  text: { fontSize: 15, lineHeight: 22 },
  strong: { fontWeight: '600' },
  note: { fontSize: 13, lineHeight: 18 },
  code: { fontFamily: MONOSPACE, fontSize: 13, lineHeight: 20, padding: 10, borderRadius: 8 },
  file: { gap: 4 },
  path: { fontFamily: MONOSPACE, fontSize: 13, lineHeight: 20 },
  buttons: { flexDirection: 'row', flexWrap: 'wrap', gap: 8 },
  question: { gap: 6 },
  option: { flexDirection: 'row', alignItems: 'center', gap: 10, minHeight: 44, borderWidth: 1, borderRadius: 10, paddingHorizontal: 12, paddingVertical: 8 },
  optionText: { flex: 1 },
  input: { borderWidth: 1, borderRadius: 10, minHeight: 44, maxHeight: 140, paddingHorizontal: 12, paddingVertical: 10, fontSize: 15 },
});
