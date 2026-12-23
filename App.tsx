import { StatusBar } from 'expo-status-bar';
import { KeyboardProvider } from 'react-native-keyboard-controller';
import { SafeAreaProvider } from 'react-native-safe-area-context';

import { Shell } from './src/ui/Shell';

export default function App() {
  return (
    <SafeAreaProvider>
      <KeyboardProvider>
        <Shell />
        <StatusBar style="auto" />
      </KeyboardProvider>
    </SafeAreaProvider>
  );
}
