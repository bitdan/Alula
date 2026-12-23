import { useEffect } from 'react';

import { reportSelection } from './selectionStore';

export function useSelectionSource(): void {
  useEffect(() => {
    const report = () => {
      const selection = document.getSelection();
      const anchor = selection?.anchorNode;
      const element = anchor instanceof Element ? anchor : anchor?.parentElement;
      reportSelection(element?.closest('[data-testid="conversation"]') ? (selection?.toString() ?? '') : '');
    };
    document.addEventListener('selectionchange', report);
    return () => document.removeEventListener('selectionchange', report);
  }, []);
}
