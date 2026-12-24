import { File, Paths } from 'expo-file-system';
import { ImageManipulator, SaveFormat, type ImageRef } from 'expo-image-manipulator';
import * as ImagePicker from 'expo-image-picker';
import { Platform } from 'react-native';

import type { PreparedImage } from '../sync/images';

/** Sharp enough to read a screenshot. The agents scale larger ones down themselves. */
const LONGEST_EDGE = 2048;
/** Tried one after another until the picture is small enough. */
const QUALITIES = [
  { edge: LONGEST_EDGE, compress: 0.8 },
  { edge: LONGEST_EDGE, compress: 0.6 },
  { edge: 1536, compress: 0.6 },
  { edge: 1024, compress: 0.5 },
];
const THUMBNAIL = { edge: 192, compress: 0.6 };

/** `failed` counts the ones that could not be read. */
export type PickedImages = { images: PreparedImage[]; failed: number } | 'no_permission';

export type ImageSource = 'camera' | 'library';

/** Up to Android 9 the camera app needs access to all files, which this app does not ask for. */
export const canTakePhotos = Platform.OS !== 'android' || Platform.Version >= 29;

/** The system's own picker hands over only what is chosen, so the album needs no permission. */
export async function pickImages(source: ImageSource, count: number, bytes: number): Promise<PickedImages> {
  if (source === 'camera') {
    if (!(await ImagePicker.requestCameraPermissionsAsync()).granted) return 'no_permission';
    return prepareAll(await ImagePicker.launchCameraAsync({ mediaTypes: ['images'] }), bytes);
  }
  const options = { mediaTypes: ['images' as const], allowsMultipleSelection: true, orderedSelection: true, selectionLimit: count };
  return prepareAll(await ImagePicker.launchImageLibraryAsync(options), bytes);
}

/** What was picked while the system ended the app to make room for the camera. */
export async function takeInterruptedImages(bytes: number): Promise<PickedImages | null> {
  if (Platform.OS !== 'android') return null;
  const result = await ImagePicker.getPendingResultAsync();
  return result && 'assets' in result ? prepareAll(result, bytes) : null;
}

async function prepareAll(result: ImagePicker.ImagePickerResult, bytes: number): Promise<PickedImages> {
  const images: PreparedImage[] = [];
  let failed = 0;
  // One at a time: a photo takes a lot of memory once it is decoded.
  for (const { uri } of result.assets ?? []) {
    try {
      images.push(await prepare(uri, bytes));
    } catch {
      failed += 1;
    } finally {
      deleteCopy(uri);
    }
  }
  return { images, failed };
}

/** Writes the pixels anew, so nothing else in the file is left: no place, time or camera. */
async function prepare(uri: string, bytes: number): Promise<PreparedImage> {
  const picture = await ImageManipulator.manipulate(uri, { maxWidth: LONGEST_EDGE, maxHeight: LONGEST_EDGE }).renderAsync();
  try {
    for (const quality of QUALITIES) {
      const data = await encode(picture, quality);
      const size = (data.length / 4) * 3 - (data.endsWith('==') ? 2 : data.endsWith('=') ? 1 : 0);
      if (size <= bytes) return { data, size, thumbnail: `data:image/jpeg;base64,${await encode(picture, THUMBNAIL)}` };
    }
  } finally {
    picture.release();
  }
  throw new Error('Too large');
}

/** The JPEG in base64. */
async function encode(picture: ImageRef, { edge, compress }: { edge: number; compress: number }): Promise<string> {
  const isSmaller = Math.max(picture.width, picture.height) > edge;
  const scaled = isSmaller ? await ImageManipulator.manipulate(picture, { maxWidth: edge, maxHeight: edge }).renderAsync() : picture;
  try {
    const { uri, base64 } = await scaled.saveAsync({ format: SaveFormat.JPEG, compress, base64: true });
    deleteCopy(uri);
    if (!base64) throw new Error('No data');
    return base64;
  } finally {
    if (isSmaller) scaled.release();
  }
}

/** The picker and the encoder leave files in the cache, the picker's with everything the camera wrote. */
function deleteCopy(uri: string): void {
  if (!uri.startsWith(Paths.cache.uri)) return;
  try {
    new File(uri).delete();
  } catch {
    // The system clears the cache when it needs the space.
  }
}
