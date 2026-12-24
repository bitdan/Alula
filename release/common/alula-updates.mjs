// Alula 的应用内更新：构建时要传入的变量，以及发布时签名的更新清单（appcast）。供
// `.github/workflows/alula-build.yml` 使用；上游的 config.mjs 和 sign-updates.mjs 写死了 winc.si 和
// AppImage，这里另写。
//
//   node release/common/alula-updates.mjs public-key
//     由 WINC_UPDATE_PRIVATE_KEY 推出公钥并输出；没有配置私钥时输出空行，格式不对时报错。
//   node release/common/alula-updates.mjs config --tag <标签> [--public-key <公钥>]
//     输出构建时要设的变量，在 GitHub Actions 中加进后续步骤的环境。没有公钥时不启用更新。
//   node release/common/alula-updates.mjs feeds --tag <标签> --public-key <公钥> --dir <发布文件> [--skip macos]
//     用 WINC_UPDATE_PRIVATE_KEY 给各平台的包签名，在同一目录写出六份 appcast；--skip 是这次没打包的
//     系统，不写它的。
import { appendFileSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { requireFile } from "./collect-assets.mjs";
import { publicKey, signBytes, signFeed, signingKey, verificationKey, verifyFeed } from "./update-signing.mjs";
import { workspaceVersion } from "./version.mjs";

const REPOSITORY = "bitdan/Alula";

// 各平台的清单，文件名须与应用请求的一致：macOS 见 xtask/src/sparkle.rs，其他见 `updates` 模块的
// `FEED_FILE`。每个包一项，`arch` 是应用用来比较的架构名。
//
// Windows 的便携版读同一份清单，取其中任意一项的版本来提醒；Linux 的包也只用来提醒。以后若提供
// AppImage，清单里只能列 AppImage：它会下载选中的那一项来替换自己。
const feeds = [
  { file: "appcast-macos-arm64.xml", platform: "macos-arm64", os: "macos", arch: "arm64", packages: [[".dmg"]] },
  { file: "appcast-macos-x86_64.xml", platform: "macos-x64", os: "macos", arch: "x86_64", packages: [[".dmg"]] },
  { file: "appcast-windows.xml", platform: "windows-x64", os: "windows", arch: "x86_64", packages: [["-setup.exe", "nsis"], [".msi", "msi"]] },
  { file: "appcast-windows-arm64.xml", platform: "windows-arm64", os: "windows", arch: "aarch64", packages: [["-setup.exe", "nsis"], [".msi", "msi"]] },
  { file: "appcast-linux.xml", platform: "linux-x64", os: "linux", arch: "x86_64", packages: [[".tar.gz"], [".deb"]] },
  { file: "appcast-linux-arm64.xml", platform: "linux-arm64", os: "linux", arch: "aarch64", packages: [[".tar.gz"], [".deb"]] },
];

/** 标签 `alula-v0.3.1030-2` 对应的版本 `0.3.1030.2`；`version` 是 VERSION 的内容。 */
export function buildVersion(tag, version) {
  const prefix = `alula-v${version}-`;
  const number = tag.startsWith(prefix) ? tag.slice(prefix.length) : "";
  if (!/^\d+\.\d+\.\d+$/.test(version)) throw new Error(`VERSION 应为三段数字：${version}`);
  if (!/^[1-9]\d*$/.test(number)) throw new Error(`标签 ${tag} 应为 ${prefix}<序号>`);
  return `${version}.${number}`;
}

/** 构建时要设的变量。服务程序取自本版的发布，更新清单取自标为最新的发布。 */
export function buildEnvironment({ tag, version, key = "", repository = REPOSITORY }) {
  const releases = `https://github.com/${repository}/releases`;
  const environment = {
    WINC_BUILD_VERSION: buildVersion(tag, version),
    WINC_SERVER_CHANNELS: `alula=${releases}/download/${tag}`,
  };
  if (key) {
    verificationKey(key);
    environment.WINC_UPDATE_CHANNELS = `alula=${releases}/latest/download`;
    environment.WINC_UPDATE_PUBLIC_KEY = key;
  }
  return environment;
}

const escape = (value) => String(value).replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;").replaceAll('"', "&quot;");

/** 给 `directory` 中的包签名，写出各平台的清单，返回清单的文件名。`skip` 是没打包的系统。 */
export function writeFeeds({ tag, version, directory, key, repository = REPOSITORY, base, skip = "" }) {
  if (skip && !feeds.some(({ os }) => os === skip)) throw new Error(`没有这个系统：${skip}`);
  const wanted = feeds.filter(({ os }) => os !== skip);
  const build = buildVersion(tag, version);
  const from = base ?? `https://github.com/${repository}/releases/download/${tag}`;
  const stem = `Alula-${version}`;
  // 先确认包都在，再写文件。
  for (const { platform, packages } of wanted) {
    for (const [suffix] of packages) requireFile(join(directory, `${stem}-${platform}${suffix}`));
  }
  const verifying = verificationKey(publicKey(key));
  for (const { file, platform, os, arch, packages } of wanted) {
    const items = packages.map(([suffix, installer]) => {
      const name = `${stem}-${platform}${suffix}`;
      const bytes = readFileSync(join(directory, name));
      return [
        "    <item>",
        `      <title>${escape(build)}</title>`,
        `      <sparkle:version>${escape(build)}</sparkle:version>`,
        `      <sparkle:shortVersionString>${escape(build)}</sparkle:shortVersionString>`,
        ...(os === "macos" ? ["      <sparkle:minimumSystemVersion>11.0</sparkle:minimumSystemVersion>"] : []),
        `      <enclosure url="${escape(`${from}/${encodeURIComponent(name)}`)}" length="${bytes.length}" type="application/octet-stream" sparkle:os="${os}" arch="${arch}"${installer ? ` installer="${installer}"` : ""} sparkle:edSignature="${signBytes(bytes, key)}"/>`,
        "    </item>",
        "",
      ].join("\n");
    });
    const feed = signFeed(
      `<?xml version="1.0" encoding="utf-8"?>\n<rss version="2.0" xmlns:sparkle="http://www.andymatuschak.org/xml-namespaces/sparkle">\n  <channel>\n    <title>Alula</title>\n${items.join("")}  </channel>\n</rss>\n`,
      key,
    );
    if (!verifyFeed(feed, verifying)) throw new Error(`${file} 的签名核对不通过`);
    writeFileSync(join(directory, file), feed);
  }
  return wanted.map(({ file }) => file);
}

function main() {
  const [command, ...args] = process.argv.slice(2);
  const value = (flag) => args.includes(flag) ? args[args.indexOf(flag) + 1] ?? "" : "";
  const repository = process.env.GITHUB_REPOSITORY || REPOSITORY;
  const version = workspaceVersion();
  if (command === "public-key") {
    console.log((process.env.WINC_UPDATE_PRIVATE_KEY ?? "").trim() ? publicKey(signingKey()) : "");
  } else if (command === "config") {
    const environment = buildEnvironment({ tag: value("--tag"), version, key: value("--public-key"), repository });
    const lines = Object.entries(environment).map(([name, content]) => `${name}=${content}\n`).join("");
    process.stdout.write(lines);
    if (process.env.GITHUB_ENV) appendFileSync(process.env.GITHUB_ENV, lines);
  } else if (command === "feeds") {
    if (!value("--dir")) throw new Error("缺少 --dir");
    const key = signingKey();
    // 各平台的程序里已编入开始构建时的公钥；期间换过密钥的话，签出来的包它们都不认。
    if (publicKey(key) !== value("--public-key")) throw new Error("签名密钥与编进程序的公钥不是一对，请重新构建");
    console.log(writeFeeds({ tag: value("--tag"), version, directory: value("--dir"), key, repository, skip: value("--skip") }).join("\n"));
  } else {
    throw new Error("用法：alula-updates.mjs public-key | config --tag <标签> [--public-key <公钥>] | feeds --tag <标签> --public-key <公钥> --dir <目录> [--skip macos]");
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try { main(); } catch (error) { console.error(error.message); process.exitCode = 1; }
}
