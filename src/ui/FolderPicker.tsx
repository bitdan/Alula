import { CornerLeftUp, Folder } from 'lucide-react-native';
import { useEffect, useState } from 'react';
import { ScrollView, StyleSheet, Text, View } from 'react-native';

import { useStrings } from '../i18n/strings';
import type { Folders, Project } from '../protocol/types';
import type { Computer } from '../sync/computer';
import { Button } from './Button';
import { Group, GroupRow } from './Group';
import { folderName, matches } from './model';
import { SearchBox } from './SearchBox';
import { useTheme } from './theme';

/** Goes through the folders of the computer, one level at a time. */
export function FolderPicker({ computer, onChoose }: { computer: Computer; onChoose: (project: Project) => void }) {
  const theme = useTheme();
  const strings = useStrings();
  const [wanted, setWanted] = useState<{ path: string | null }>({ path: null });
  const [shown, setShown] = useState<Folders | null>(null);
  const [answered, setAnswered] = useState<{ wanted: object; failure: string } | null>(null);
  const [query, setQuery] = useState('');

  useEffect(() => {
    let isCurrent = true;
    void computer.getFolders(wanted.path).then((answer) => {
      if (!isCurrent) return;
      const failure = typeof answer !== 'string' ? '' : answer === 'not_found' ? strings.folderFailed : strings.errors[answer];
      setAnswered({ wanted, failure });
      if (typeof answer === 'string') return;
      setShown(answer);
      setQuery('');
    });
    return () => {
      isCurrent = false;
    };
  }, [computer, strings, wanted]);

  const open = (path: string | null) => setWanted({ path });
  const isLoading = answered?.wanted !== wanted;
  const message = isLoading ? strings.loadingShort : answered.failure;
  const path = shown?.path ?? null;
  const folders = shown?.folders ?? [];
  const isLong = folders.length > 8;
  return (
    <>
      <ScrollView key={path} keyboardShouldPersistTaps="handled" contentContainerStyle={styles.content}>
        <Text style={[styles.path, { color: theme.muted }]}>{path ?? strings.thisComputer}</Text>
        {isLong && (
          <View style={styles.search}>
            <SearchBox onChange={setQuery} />
          </View>
        )}
        {message !== '' && <Text style={[styles.hint, { color: theme.muted }]}>{message}</Text>}
        {!shown && !isLoading && <Button label={strings.retry} onPress={() => open(null)} />}
        <Group>
          {path !== null && <GroupRow icon={CornerLeftUp} label={strings.parentFolder} onPress={() => open(shown?.parent ?? null)} />}
          {folders
            .filter(({ name }) => !isLong || matches(query, name))
            .map((folder) => (
              <GroupRow key={folder.path} icon={Folder} label={folder.name} onPress={() => open(folder.path)} />
            ))}
        </Group>
        {shown && folders.length === 0 && <Text style={[styles.hint, { color: theme.muted }]}>{strings.noFolders}</Text>}
        {shown?.more && <Text style={[styles.hint, { color: theme.muted }]}>{strings.moreFolders}</Text>}
      </ScrollView>
      {/* A whole drive is not a project. */}
      {path !== null && shown?.parent !== null && (
        <View style={styles.footer}>
          <Button kind="filled" label={strings.useFolder(folderName(path))} onPress={() => onChoose({ path, name: folderName(path) })} />
        </View>
      )}
    </>
  );
}

const styles = StyleSheet.create({
  content: { paddingHorizontal: 16, paddingTop: 4, paddingBottom: 20, gap: 12 },
  path: { fontSize: 13, paddingHorizontal: 14 },
  hint: { fontSize: 14, lineHeight: 20, paddingHorizontal: 14 },
  search: { flexDirection: 'row' },
  footer: { paddingHorizontal: 16, paddingVertical: 10 },
});
