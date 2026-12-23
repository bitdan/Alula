import { Eye, FilePen, Hand, ListChecks, ShieldAlert, SlidersHorizontal, type LucideIcon } from 'lucide-react-native';
import { useState } from 'react';
import { StyleSheet, Text, View } from 'react-native';

import { useStrings } from '../i18n/strings';
import type { Access, Effort, Model, PermissionMode } from '../protocol/types';
import { Group, GroupRow } from './Group';
import { matches } from './model';
import { SearchBox } from './SearchBox';
import { useTheme } from './theme';

/** Lists to choose from, for a session that exists and for one that is about to start. */

const MODE_ICONS: Record<string, LucideIcon> = {
  default: Hand,
  plan: ListChecks,
  acceptEdits: FilePen,
  'accept-edits': FilePen,
  auto: FilePen,
  'read-only': Eye,
};

export function mayUse(mode: PermissionMode, access: Access): boolean {
  return access === 'full_auto' || (access === 'operate' && !mode.fullAuto);
}

type ModeChoicesProps = {
  modes: readonly PermissionMode[];
  current: string;
  access: Access;
  disabled: boolean;
  onChoose: (mode: PermissionMode) => void;
};

export function ModeChoices({ modes, current, access, disabled, onChoose }: ModeChoicesProps) {
  const theme = useTheme();
  const strings = useStrings();
  if (modes.length === 0) return <Text style={[styles.hint, { color: theme.muted }]}>{strings.noModes}</Text>;
  return (
    <Group title={strings.mode}>
      {modes.map((mode) => {
        const isAllowed = mayUse(mode, access);
        const note = mode.fullAuto && !isAllowed ? strings.fullAutoNeedsAccess : strings.modeNotes[mode.id];
        return (
          <GroupRow
            key={mode.id}
            icon={mode.fullAuto ? ShieldAlert : (MODE_ICONS[mode.id] ?? SlidersHorizontal)}
            {...(mode.fullAuto && { iconColor: theme.warning })}
            label={mode.name}
            {...(note !== undefined && { note })}
            isChosen={mode.id === current}
            disabled={disabled || !isAllowed}
            onPress={() => onChoose(mode)}
          />
        );
      })}
    </Group>
  );
}

const SEARCHED_FROM = 9;

type ModelChoicesProps = { models: readonly Model[]; current: string | null; disabled: boolean; onChoose: (model: Model) => void };

export function ModelChoices({ models, current, disabled, onChoose }: ModelChoicesProps) {
  const theme = useTheme();
  const strings = useStrings();
  const [query, setQuery] = useState('');
  if (models.length === 0) return <Text style={[styles.hint, { color: theme.muted }]}>{strings.modelsLoading}</Text>;
  const found = models.filter((model) => matches(query, model.name, model.id));
  return (
    <>
      {models.length >= SEARCHED_FROM && (
        <View style={styles.search}>
          <SearchBox onChange={setQuery} />
        </View>
      )}
      {found.length === 0 && <Text style={[styles.hint, { color: theme.muted }]}>{strings.nothingFound}</Text>}
      <Group>
        {found.map((model) => (
          <GroupRow
            key={model.id}
            label={model.name}
            note={model.detail}
            isChosen={model.id === current}
            disabled={disabled}
            onPress={() => onChoose(model)}
          />
        ))}
      </Group>
    </>
  );
}

type EffortChoicesProps = { efforts: readonly Effort[]; current: string | null; disabled: boolean; onChoose: (effort: Effort) => void };

export function EffortChoices({ efforts, current, disabled, onChoose }: EffortChoicesProps) {
  return (
    <Group>
      {efforts.map((effort) => (
        <GroupRow key={effort.id} label={effort.name} isChosen={effort.id === current} disabled={disabled} onPress={() => onChoose(effort)} />
      ))}
    </Group>
  );
}

const styles = StyleSheet.create({
  hint: { fontSize: 14, lineHeight: 20, paddingHorizontal: 14, paddingVertical: 8 },
  search: { flexDirection: 'row' },
});
