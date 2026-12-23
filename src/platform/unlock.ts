import * as LocalAuthentication from 'expo-local-authentication';

export type UnlockResult = 'unlocked' | 'cancelled' | 'no_screen_lock';

/** Asks for the fingerprint, face or screen lock. A device without any of them cannot pass. */
export async function confirmOwner(reason: string): Promise<UnlockResult> {
  const level = await LocalAuthentication.getEnrolledLevelAsync();
  if (level === LocalAuthentication.SecurityLevel.NONE) return 'no_screen_lock';
  const result = await LocalAuthentication.authenticateAsync({ promptMessage: reason });
  return result.success ? 'unlocked' : 'cancelled';
}
