import { useEffect, useState } from 'react';
import { Alert, ScrollView, StyleSheet } from 'react-native';

import { useStrings } from '../i18n/strings';
import type { ModelOptions, PermissionMode } from '../protocol/types';
import type { ActionResult, Computer, LocalSession } from '../sync/computer';
import { BottomSheet } from './BottomSheet';
import { EffortChoices, ModeChoices, ModelChoices } from './choices';
import { Group, GroupRow } from './Group';
import { AGENTS } from './model';
import { useComputer } from './useComputer';

type SessionSettingsProps = {
  computer: Computer;
  session: LocalSession;
  onClose: () => void;
  /** Goes to another session, once the agent was changed. */
  onOpen: (key: string) => void;
  /** The history cannot go along: start an empty one with this agent. */
  onNewChat: (agent: string) => void;
};

type Page = 'main' | 'agent' | 'model' | 'effort';

/** Agent, model, effort and permissions of a session. */
export function SessionSettings({ computer, session, onClose, onOpen, onNewChat }: SessionSettingsProps) {
  const strings = useStrings();
  const access = useComputer(computer, (state) => state.access);
  const isOnline = useComputer(computer, (state) => state.status === 'online');
  const [page, setPage] = useState<Page>('main');
  const [isChanging, setIsChanging] = useState(false);
  const hasModels = session.model !== null;
  const options = useModelOptions(computer, session, hasModels && isOnline);
  const efforts = options?.models.find((model) => model.id === options.model)?.efforts ?? [];
  const disabled = access === 'read' || !isOnline || isChanging;

  const run = async <T,>(action: Promise<T>): Promise<T> => {
    setIsChanging(true);
    try {
      return await action;
    } finally {
      setIsChanging(false);
    }
  };
  const change = async (action: Promise<ActionResult>, failed = strings.errors.failed) => {
    const result = await run(action);
    if (result !== 'ok') Alert.alert(result === 'failed' ? failed : strings.errors[result]);
    else setPage('main');
  };
  const chooseMode = (mode: PermissionMode) => {
    if (mode.id !== session.mode) void change(computer.setMode(session.key, mode.id), strings.modeNotChanged);
  };
  const chooseAgent = async (agent: string) => {
    if (agent === session.agent) {
      setPage('main');
      return;
    }
    if (!session.carry.includes(agent)) {
      onClose();
      onNewChat(agent);
      return;
    }
    const started = await run(computer.carrySession(session.key, agent));
    if (started.result !== 'ok') {
      Alert.alert(strings.errors[started.result]);
      return;
    }
    onClose();
    onOpen(started.key);
  };
  const agentName = strings.agents[session.agent] ?? session.agent;
  const titles = { main: strings.sessionSettings, agent: strings.agent, model: strings.model, effort: strings.effort };

  return (
    <BottomSheet title={titles[page]} onBack={page === 'main' ? undefined : () => setPage('main')} onClose={onClose}>
      <ScrollView key={page} keyboardShouldPersistTaps="handled" contentContainerStyle={styles.content}>
        {page === 'main' && (
          <>
            <Group>
              {hasModels && <GroupRow label={strings.agent} value={agentName} disabled={disabled} onPress={() => setPage('agent')} />}
              {hasModels && <GroupRow label={strings.model} value={session.model || strings.usual} disabled={disabled} onPress={() => setPage('model')} />}
              {(session.effort !== '' || efforts.length > 0) && (
                <GroupRow label={strings.effort} value={session.effort || strings.usual} disabled={disabled || efforts.length === 0} onPress={() => setPage('effort')} />
              )}
            </Group>
            <ModeChoices modes={session.modes} current={session.mode} access={access} disabled={disabled} onChoose={chooseMode} />
          </>
        )}
        {page === 'agent' && (
          <Group>
            {AGENTS.map((agent) => (
              <GroupRow
                key={agent}
                label={strings.agents[agent] ?? agent}
                note={agent === session.agent ? '' : session.carry.includes(agent) ? strings.carries : strings.startsEmpty}
                isChosen={agent === session.agent}
                disabled={disabled}
                onPress={() => void chooseAgent(agent)}
              />
            ))}
          </Group>
        )}
        {page === 'model' && (
          <ModelChoices
            models={options?.models ?? []}
            current={options?.model ?? null}
            disabled={disabled}
            onChoose={(model) => void change(computer.setModel(session.key, { model: model.id }))}
          />
        )}
        {page === 'effort' && (
          <EffortChoices
            efforts={efforts}
            current={options?.effort ?? null}
            disabled={disabled}
            onChoose={(effort) => void change(computer.setModel(session.key, { effort: effort.id }))}
          />
        )}
      </ScrollView>
    </BottomSheet>
  );
}

const ASK_AGAIN_MS = 2000;

/** Asked again when the choice changed, and as long as the agent has not said what there is. */
function useModelOptions(computer: Computer, session: LocalSession, isWanted: boolean): ModelOptions | null {
  const [options, setOptions] = useState<ModelOptions | null>(null);
  const { key, model, effort } = session;
  useEffect(() => {
    if (!isWanted) return;
    let isCurrent = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const ask = async () => {
      const answer = await computer.getModelOptions(key);
      if (!isCurrent) return;
      if (answer) setOptions(answer);
      if (!answer?.models.length) timer = setTimeout(() => void ask(), ASK_AGAIN_MS);
    };
    void ask();
    return () => {
      isCurrent = false;
      clearTimeout(timer);
    };
  }, [computer, key, model, effort, isWanted]);
  return options;
}

const styles = StyleSheet.create({ content: { paddingHorizontal: 16, paddingTop: 4, paddingBottom: 20, gap: 18 } });
