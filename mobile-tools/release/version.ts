/**
 * Android compares only this number, and it must grow with every release. It is made of the version
 * in mobile-android/version.txt, which its build reads the same way: 1.2.3 becomes 1002003.
 */
export function versionCodeOf(version: string): number {
  const parts = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.exec(version);
  const [major = NaN, minor = NaN, patch = NaN] = (parts ?? []).slice(1).map(Number);
  const code = major * 1_000_000 + minor * 1000 + patch;
  // Android takes no more than 2,100,000,000.
  if (!(minor < 1000 && patch < 1000 && code > 0 && code <= 2_100_000_000)) throw new Error(`Not a version for a release: ${version}`);
  return code;
}
