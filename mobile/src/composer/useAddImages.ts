import { useEffect, useState } from 'react';
import { Alert } from 'react-native';

import { useStrings } from '../i18n/strings';
import { pickImages, takeInterruptedImages, type ImageSource, type PickedImages } from '../platform/images';
import type { Computer } from '../sync/computer';
import { useComputer } from '../ui/useComputer';

/** Puts pictures into the draft of a session. They get there even if the user leaves it meanwhile. */
export function useAddImages(computer: Computer, sessionKey: string) {
  const strings = useStrings();
  const limits = useComputer(computer, (state) => state.imageLimits);
  const images = useComputer(computer, () => computer.getDraft(sessionKey).images);
  const [isAdding, setIsAdding] = useState(false);
  const [bytes] = useState(limits?.bytes);

  // Once, after the app was started again in place of the one that opened the camera.
  useEffect(() => {
    if (bytes === undefined) return;
    void takeInterruptedImages(bytes)
      .then((picked) => (picked && picked !== 'no_permission' ? computer.addImages(sessionKey, picked.images) : true))
      .catch(() => undefined);
  }, [bytes, computer, sessionKey]);

  const room = limits ? limits.count - images.length : 0;
  const add = async (source: ImageSource) => {
    if (!limits || room <= 0 || isAdding) return;
    setIsAdding(true);
    const picked: PickedImages = await pickImages(source, room, limits.bytes).catch(() => ({ images: [], failed: 1 }));
    const isKept = picked === 'no_permission' || (await computer.addImages(sessionKey, picked.images));
    setIsAdding(false);
    if (picked === 'no_permission') Alert.alert(strings.noCameraForPhotos);
    else if (picked.failed > 0 || !isKept) Alert.alert(strings.imageFailed);
  };
  return { images, isAdding, canAdd: limits !== null, limit: limits?.count ?? 0, hasRoom: room > 0, add };
}
