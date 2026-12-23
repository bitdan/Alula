import { StatusBar } from 'expo-status-bar';
import { KeyboardProvider } from 'react-native-keyboard-controller';
import { SafeAreaProvider } from 'react-native-safe-area-context';

import { Shell } from './src/ui/Shell';

export default function App() {
  return (
    <SafeAreaProvider>
      {/* Without these the provider insets the app itself and the white window shows behind the system bars. */}
      <KeyboardProvider statusBarTranslucent navigationBarTranslucent>
        <Shell />
        <StatusBar style="auto" />
      </KeyboardProvider>
    </SafeAreaProvider>
  );
}
