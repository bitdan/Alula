const { withAppBuildGradle } = require('expo/config-plugins');

const APPLY = 'apply from: "../../plugins/releaseSigning.gradle"';

/** `android/` is generated, so the signing of releases is added to it every time. */
module.exports = (config) =>
  withAppBuildGradle(config, (gradle) => {
    if (!gradle.modResults.contents.includes(APPLY)) gradle.modResults.contents += `\n${APPLY}\n`;
    return gradle;
  });
