import { CameraView, useCameraPermissions } from 'expo-camera';
import * as Device from 'expo-device';
import { useState } from 'react';
import { ActivityIndicator, Platform, StyleSheet, Text, TextInput, View } from 'react-native';
import { KeyboardAwareScrollView } from 'react-native-keyboard-controller';

import { useStrings } from '../i18n/strings';
import { paired } from '../platform/paired';
import { parsePairingLink, type PairingLink } from '../protocol/pairing';
import { Button } from './Button';
import { MONOSPACE, useTheme } from './theme';

/** Nothing is connected to before the user has seen the addresses and said yes. */
export function PairScreen({ onPaired }: { onPaired: () => void }) {
  const theme = useTheme();
  const strings = useStrings();
  const [permission, requestPermission] = useCameraPermissions();
  const [isScanning, setIsScanning] = useState(false);
  const [link, setLink] = useState<PairingLink | null>(null);
  const [text, setText] = useState('');
  const [name, setName] = useState(() => Device.deviceName ?? Device.modelName ?? '');
  const [isPairing, setIsPairing] = useState(false);
  const [error, setError] = useState('');

  const read = (value: string) => {
    const result = parsePairingLink(value);
    setIsScanning(false);
    if (typeof result === 'string') {
      setError(strings.linkErrors[result]);
      return;
    }
    setError('');
    setText('');
    setLink(result);
  };
  const scan = async () => {
    const { granted } = permission?.granted ? permission : await requestPermission();
    setError(granted ? '' : strings.cameraDenied);
    setIsScanning(granted);
  };
  const connect = async (confirmed: PairingLink) => {
    setIsPairing(true);
    setError('');
    try {
      const deviceName = name.trim() || (Platform.OS === 'ios' ? 'iOS' : 'Android');
      const result = await paired.pair(confirmed, deviceName, Platform.OS === 'ios' ? 'ios' : 'android');
      if (result.ok) {
        onPaired();
        return;
      }
      if (result.reason === 'unreachable') setError(strings.pairUnreachable);
      else if (result.reason === 'pair_failed') setError(strings.pairRejected);
      else setError(strings.pairFailed);
    } catch {
      setError(strings.pairFailed);
    }
    setIsPairing(false);
  };

  const input = [styles.input, { color: theme.text, borderColor: theme.border, backgroundColor: theme.card }];
  const errorText = error !== '' && (
    <Text accessibilityLiveRegion="assertive" style={[styles.text, { color: theme.danger }]}>
      {error}
    </Text>
  );

  if (link) {
    return (
      <KeyboardAwareScrollView keyboardShouldPersistTaps="handled" contentContainerStyle={styles.content}>
        <Text accessibilityRole="header" style={[styles.title, { color: theme.text }]}>
          {strings.confirmTitle}
        </Text>
        <Text style={[styles.label, { color: theme.muted }]}>{strings.addresses}</Text>
        {link.addresses.map((address) => (
          <Text key={address} selectable style={[styles.address, { color: theme.text }]}>
            {address}
          </Text>
        ))}
        <Text style={[styles.text, { color: theme.muted }]}>{strings.confirmHint}</Text>
        <Text style={[styles.label, { color: theme.muted }]}>{strings.deviceName}</Text>
        <TextInput accessibilityLabel={strings.deviceName} defaultValue={name} maxLength={60} onChangeText={setName} style={input} />
        {errorText}
        {isPairing && <ActivityIndicator color={theme.accent} />}
        <View style={styles.buttons}>
          <Button
            kind="filled"
            label={isPairing ? strings.connecting : strings.connect}
            disabled={isPairing}
            onPress={() => void connect(link)}
          />
          <Button
            label={strings.cancel}
            disabled={isPairing}
            onPress={() => {
              setLink(null);
              setError('');
            }}
          />
        </View>
      </KeyboardAwareScrollView>
    );
  }
  return (
    <KeyboardAwareScrollView keyboardShouldPersistTaps="handled" contentContainerStyle={styles.content}>
      <Text accessibilityRole="header" style={[styles.title, { color: theme.text }]}>
        {strings.pairTitle}
      </Text>
      <Text style={[styles.text, { color: theme.muted }]}>{strings.pairIntro}</Text>
      {isScanning ? (
        <>
          <CameraView
            style={styles.camera}
            barcodeScannerSettings={{ barcodeTypes: ['qr'] }}
            onBarcodeScanned={({ data }) => read(data)}
          />
          <Button label={strings.cancel} onPress={() => setIsScanning(false)} />
        </>
      ) : (
        <Button kind="filled" label={strings.scan} onPress={() => void scan()} />
      )}
      <Text style={[styles.label, { color: theme.muted }]}>{strings.paste}</Text>
      <TextInput
        accessibilityLabel={strings.paste}
        autoCapitalize="none"
        autoCorrect={false}
        onChangeText={setText}
        placeholder={strings.pasteHint}
        placeholderTextColor={theme.muted}
        style={input}
      />
      {errorText}
      <Button kind="outline" label={strings.next} disabled={text.trim() === ''} onPress={() => read(text)} />
    </KeyboardAwareScrollView>
  );
}

const styles = StyleSheet.create({
  content: { width: '100%', maxWidth: 520, alignSelf: 'center', padding: 20, gap: 12 },
  title: { fontSize: 24, fontWeight: '700' },
  text: { fontSize: 15, lineHeight: 22 },
  label: { fontSize: 13, marginTop: 8 },
  address: { fontFamily: MONOSPACE, fontSize: 15, lineHeight: 22 },
  input: { borderWidth: 1, borderRadius: 10, minHeight: 44, paddingHorizontal: 12, fontSize: 15 },
  camera: { width: '100%', aspectRatio: 1, borderRadius: 12, overflow: 'hidden' },
  buttons: { flexDirection: 'row', gap: 8, marginTop: 8 },
});
