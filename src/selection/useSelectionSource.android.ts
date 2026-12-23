import * as Clipboard from 'expo-clipboard';
import { useEffect } from 'react';
import { TextInput } from 'react-native';

import { reportSelection } from './selectionStore';

/**
 * React Native reports no selection for Android text, and adding an entry to the system's
 * selection menu needs a native module. So quoting takes two steps here: the system's own "Copy",
 * then the quote bar, which this shows for what was just copied.
 */
export function useSelectionSource(): void {
  useEffect(() => {
    const subscription = Clipboard.addClipboardListener(() => {
      // Copying from the message box is ordinary editing, not something to quote.
      if (TextInput.State.currentlyFocusedInput()) return;
      Clipboard.getStringAsync().then(reportSelection, () => undefined);
    });
    return () => subscription.remove();
  }, []);
}
