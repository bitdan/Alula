import { FolderOpen } from 'lucide-react-native';
import { useEffect, useRef, useState } from 'react';
import { Alert, ScrollView, StyleSheet, Text, TextInput, View } from 'react-native';

import { type Strings, useStrings } from '../i18n/strings';
import type { Access, AgentOptions, Project, StartOptions } from '../protocol/types';
import type { Computer, StartResult } from '../sync/computer';
import { BottomSheet } from './BottomSheet';
import { Button } from './Button';
import { EffortChoices, mayUse, ModeChoices, ModelChoices } from './choices';
import { FolderPicker } from './FolderPicker';
import { Group, GroupRow } from './Group';
import { matches } from './model';
import { SearchBox } from './SearchBox';
import { useTheme } from './theme';
import { useComputer } from './useComputer';

/** Where to start from: the session it was opened from, or nothing. */
export type NewChatStart = {
  project?: Project;
  /** The name alone, from a computer too old to say which project it is. */
  folder?: string;
  agent?: string;
};

type NewChatProps = { computer: Computer; start: NewChatStart; onClose: () => void; onOpen: (key: string) => void };

type Page = 'main' | 'project' | 'folder' | 'place' | 'agent' | 'model' | 'effort' | 'mode';
type Choice = { project: Project | null; agent: string; model: string | null; effort: string | null; mode: string; isWorktree: boolean };

export function NewChat({ computer, start, onClose, onOpen }: NewChatProps) {
  const theme = useTheme();
  const strings = useStrings();
  const access = useComputer(computer, (state) => state.access);
  const isOnline = useComputer(computer, (state) => state.status === 'online');
  const [page, setPage] = useState<Page>('main');
  const [options, setOptions] = useState<StartOptions | null>(null);
  const [choice, setChoice] = useState<Choice | null>(null);
  const [isFailed, setIsFailed] = useState(false);
  const [isStarting, setIsStarting] = useState(false);
  const [query, setQuery] = useState('');
  const text = useRef('');
  const [hasText, setHasText] = useState(false);

  useEffect(() => {
    if (options || isFailed || !isOnline) return;
    let isCurrent = true;
    void computer.getStartOptions().then((answer) => {
      if (!isCurrent) return;
      setIsFailed(answer === null);
      setOptions(answer);
      if (answer) setChoice(firstChoice(answer, start, computer.getState().access));
    });
    return () => {
      isCurrent = false;
    };
  }, [computer, isFailed, isOnline, options, start]);

  const agent = options?.agents.find((candidate) => candidate.id === choice?.agent);
  const project = choice?.project;
  const projects = options && project && !options.projects.some(({ path }) => path === project.path) ? [project, ...options.projects] : (options?.projects ?? []);
  const model = agent?.models.find((candidate) => candidate.id === choice?.model);
  const effort = model?.efforts.find((candidate) => candidate.id === choice?.effort);
  const mode = agent?.modes.find((candidate) => candidate.id === choice?.mode);
  const choose = (change: Partial<Choice>) => {
    if (choice) setChoice({ ...choice, ...change });
    setPage('main');
  };

  const send = async () => {
    if (!choice?.project) return;
    setIsStarting(true);
    const started = await computer.startSession({
      project: choice.project.path,
      agent: choice.agent,
      text: text.current.trim(),
      ...(choice.model !== null && { model: choice.model }),
      ...(choice.effort !== null && { effort: choice.effort }),
      ...(choice.mode !== '' && { mode: choice.mode }),
      ...(choice.isWorktree && { worktree: true as const }),
    });
    setIsStarting(false);
    if (started.result !== 'ok') {
      Alert.alert(whyNotStarted(started.result, choice.isWorktree, strings));
      return;
    }
    onClose();
    onOpen(started.key);
  };

  const titles = { main: strings.newChat, project: strings.project, folder: strings.chooseFolder, place: strings.workIn, agent: strings.agent, model: strings.model, effort: strings.effort, mode: strings.mode };
  const hint = !isOnline ? strings.errors.offline : isFailed ? strings.noStartOptions : options ? '' : strings.loadingShort;
  return (
    <BottomSheet title={titles[page]} onBack={page === 'main' ? undefined : () => setPage(page === 'folder' ? 'project' : 'main')} onClose={onClose} closeLabel={strings.cancel}>
      {/* Stays mounted under the other pages, so what was typed is still there. */}
      <ScrollView keyboardShouldPersistTaps="handled" style={page !== 'main' && styles.hidden} contentContainerStyle={styles.content}>
        <TextInput
          accessibilityLabel={strings.messageLabel}
          multiline
          onChangeText={(value) => {
            text.current = value;
            setHasText(value.trim() !== '');
          }}
          placeholder={strings.newChatPlaceholder}
          placeholderTextColor={theme.muted}
          selectionColor={theme.accent}
          style={[styles.input, { color: theme.text, backgroundColor: theme.surface }]}
        />
        {(hint !== '' || options?.projects.length === 0) && (
          <View style={styles.hintRow}>
            <Text style={[styles.hint, { color: theme.muted }]}>{hint || strings.noProjects}</Text>
            {isFailed && isOnline && <Button label={strings.retry} onPress={() => setIsFailed(false)} />}
          </View>
        )}
        {choice && agent && (
          <Group>
            <GroupRow label={strings.project} value={project?.name ?? strings.chooseFolder} onPress={() => setPage('project')} />
            {options?.canUseWorktree && <GroupRow label={strings.workIn} value={choice.isWorktree ? strings.inNewWorktree : strings.projectFolder} onPress={() => setPage('place')} />}
            <GroupRow label={strings.agent} value={strings.agents[agent.id] ?? agent.id} onPress={() => setPage('agent')} />
            {agent.models.length > 0 && <GroupRow label={strings.model} value={model?.name ?? strings.usual} onPress={() => setPage('model')} />}
            {model && model.efforts.length > 0 && <GroupRow label={strings.effort} value={effort?.name ?? strings.usual} onPress={() => setPage('effort')} />}
            {agent.modes.length > 0 && <GroupRow label={strings.mode} value={mode?.name ?? strings.usual} onPress={() => setPage('mode')} />}
          </Group>
        )}
        <Button
          kind="filled"
          label={isStarting ? strings.starting : strings.start}
          disabled={!hasText || !project || !agent || agent.isMissing || !isOnline || isStarting}
          onPress={() => void send()}
        />
      </ScrollView>
      {page === 'folder' && <FolderPicker computer={computer} onChoose={(chosen) => choose({ project: chosen })} />}
      {page !== 'main' && page !== 'folder' && options && choice && agent && (
        <ScrollView keyboardShouldPersistTaps="handled" contentContainerStyle={styles.content}>
          {page === 'project' && (
            <>
              <Group>
                <GroupRow icon={FolderOpen} label={strings.otherFolder} onPress={() => setPage('folder')} />
              </Group>
              {projects.length > 8 && (
                <View style={styles.search}>
                  <SearchBox onChange={setQuery} />
                </View>
              )}
              <Group>
                {projects
                  .filter(({ name, path }) => projects.length <= 8 || matches(query, name, path))
                  .map(({ name, path }) => (
                    <GroupRow
                      key={path}
                      label={name}
                      note={path}
                      isChosen={path === project?.path}
                      onPress={() => {
                        setQuery('');
                        choose({ project: { path, name } });
                      }}
                    />
                  ))}
              </Group>
            </>
          )}
          {page === 'place' && (
            <Group>
              <GroupRow label={strings.projectFolder} note={strings.projectFolderNote} isChosen={!choice.isWorktree} onPress={() => choose({ isWorktree: false })} />
              <GroupRow label={strings.inNewWorktree} note={strings.newWorktreeNote} isChosen={choice.isWorktree} onPress={() => choose({ isWorktree: true })} />
            </Group>
          )}
          {page === 'agent' && (
            <Group>
              {options.agents.map((item) => (
                <GroupRow
                  key={item.id}
                  label={strings.agents[item.id] ?? item.id}
                  note={item.isMissing ? item.help || strings.agentMissing : ''}
                  isChosen={item.id === choice.agent}
                  disabled={item.isMissing}
                  onPress={() => choose(usualOf(item, access))}
                />
              ))}
            </Group>
          )}
          {page === 'model' && (
            <ModelChoices
              models={agent.models}
              current={choice.model}
              disabled={false}
              onChoose={({ id, efforts }) => {
                const isKnown = efforts.some((candidate) => candidate.id === choice.effort);
                choose({ model: id, effort: isKnown ? choice.effort : null });
              }}
            />
          )}
          {page === 'effort' && model && (
            <EffortChoices efforts={model.efforts} current={choice.effort} disabled={false} onChoose={({ id }) => choose({ effort: id })} />
          )}
          {page === 'mode' && (
            <ModeChoices modes={agent.modes} current={choice.mode} access={access} disabled={false} onChoose={({ id }) => choose({ mode: id })} />
          )}
        </ScrollView>
      )}
    </BottomSheet>
  );
}

function whyNotStarted(result: Exclude<StartResult['result'], 'ok'>, isWorktree: boolean, strings: Strings): string {
  if (result === 'not_found') return strings.projectGone;
  if (result === 'not_possible' && isWorktree) return strings.noWorktree;
  if (result === 'needs_computer' && isWorktree) return strings.setupUnapproved;
  return result === 'failed' || result === 'not_possible' ? strings.notStarted : strings.errors[result];
}

function usualOf(agent: AgentOptions, access: Access): Omit<Choice, 'project' | 'isWorktree'> {
  const usual = agent.modes.find((mode) => mode.id === agent.mode);
  // What is usual on the computer may be more than this device is allowed.
  const mode = usual && mayUse(usual, access) ? usual : agent.modes.find((candidate) => mayUse(candidate, access));
  return { agent: agent.id, model: agent.model, effort: agent.effort, mode: mode?.id ?? '' };
}

function firstChoice(options: StartOptions, start: NewChatStart, access: Access): Choice | null {
  const project = start.project ?? options.projects.find(({ name }) => name === start.folder) ?? options.projects[0] ?? null;
  const installed = options.agents.filter((agent) => !agent.isMissing);
  const agent = [start.agent, options.agent].map((id) => installed.find((candidate) => candidate.id === id)).find(Boolean) ?? installed[0];
  return agent ? { project, isWorktree: false, ...usualOf(agent, access) } : null;
}

const styles = StyleSheet.create({
  content: { paddingHorizontal: 16, paddingTop: 4, paddingBottom: 20, gap: 16 },
  hidden: { display: 'none' },
  input: { minHeight: 96, maxHeight: 200, borderRadius: 16, paddingHorizontal: 14, paddingVertical: 12, fontSize: 16, lineHeight: 22, textAlignVertical: 'top' },
  hintRow: { flexDirection: 'row', alignItems: 'center' },
  hint: { flex: 1, fontSize: 14, lineHeight: 20, paddingHorizontal: 14 },
  search: { flexDirection: 'row' },
});
