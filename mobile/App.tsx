import { StatusBar } from 'expo-status-bar';
import { KeyboardProvider } from 'react-native-keyboard-controller';
import { SafeAreaProvider } from 'react-native-safe-area-context';

import { Root } from './src/ui/Root';

export default function App() {
  return (
    <SafeAreaProvider>
      {/* Without these the provider insets the app itself and the white window shows behind the system bars. */}
      <KeyboardProvider statusBarTranslucent navigationBarTranslucent>
        <Root />
        <StatusBar style="auto" />
      </KeyboardProvider>
    </SafeAreaProvider>
  );
}
