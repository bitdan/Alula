// 由上游原文生成 Alula 的 Windows 安装脚本。
//
// installer.nsi、installer.wxs、verify.ps1 等文件保留上游原文，便于合并上游；打包时由本脚本换成
// Alula 的名称和标识，写到指定的目录：
//
//   node release/windows/brand.mjs release/out
//
// package.ps1 会自动调用。检查安装包时，先生成，再运行 release/out/verify.ps1；该脚本按自身位置
// 查找仓库根目录，因此只能生成到 release/out。
//
// 安装目录、注册表键、UpgradeCode、ProgID 等标识决定已安装的版本能否升级，发布后不得改变。为避免
// 上游的改动使安装包带上 Winc 的名称或标识，以下情况一律报错，不生成任何文件：
//
// - `rules` 中的原文不存在，或出现的次数与预期不符；
// - 出现了 `renamed` 和 `kept` 都没有列出的、含 winc 或 deeix 的名称；
// - `renamed` 或 `kept` 中的某一项已不再使用。
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

// 换成 Alula 的名称。
const renamed = {
  "Winc": "Alula",
  "winc": "alula",
  "winc.exe": "alula.exe",
  "winc.cmd": "alula.cmd",
  "Winc.lnk": "Alula.lnk",
  "winc.lnk": "alula.lnk",
  // ProgID。
  "winc.file": "alula.file",
  "winc.JSON": "alula.JSON",
  "winc.WINC-PROJECT": "alula.WINC-PROJECT",
  // UpgradeCode 的来源，见 installer.wxs 的注释。
  "com.deeix.winc": "io.github.bitdan.alula",
};

// 沿用上游的名称：随程序安装的内部文件、项目文件的扩展名、环境变量，以及脚本内部的标识符。
const kept = new Set([
  "winc.ico", "winc-pty", "winc-pty.exe", "winc-watch", "winc-installation",
  "winc-server", "winc-server-Linux-x86_64", "winc-server-Linux-aarch64", "winc-server-Darwin-arm64",
  "winc-server-Darwin-x86_64", "winc-server-Windows-x86_64", "winc-server-Windows-aarch64",
  "winc-project", "WINC-PROJECT",
  "WINC_CLOSE_DIR", "WINC_UPDATE_", "WINC_UPDATE_PARENT", "WINC_UPDATE_SETUP", "WINC_UPDATE_SHA256",
  "WINC_UPDATE_EXE", "WINC_UPDATE_KIND", "WINC_UPDATE_RELAUNCH",
  "WincRunning", "WaitForWinc", "un.WaitForWinc", "RequestCloseWinc",
  "CloseWinc", "WaitWincPty", "WincIcon", "WincExe", "WincServer", "WincLauncher", "WincLauncherCmd", "WincPath",
  "winc-installer-verification", "winc-app", "WincVerify",
]);

// 要生成的文件。`rules` 的每一项为 [原文, 替换为, 出现的次数]，先于上面的名称替换；重要的标识即使
// 按名称也能替换，仍在此写明，上游改动时才会报错。
const files = [
  {
    from: "installer.nsi",
    to: "installer.nsi",
    rules: [
      ['InstallDir "$LOCALAPPDATA\\Programs\\winc"', 'InstallDir "$LOCALAPPDATA\\Programs\\alula"', 1],
      ["Software\\DEEIX\\winc", "Software\\Alula", 9],
      ["CurrentVersion\\Uninstall\\winc", "CurrentVersion\\Uninstall\\alula", 10],
      ['"Publisher" "DEEIX"', '"Publisher" "Alula"', 1],
      ['"LegalCopyright" "DEEIX"', '"LegalCopyright" "DEEIX"', 1],
      // .winc-project 与 Winc 共用：已有程序（如同时安装的 Winc）登记时不覆盖。
      [
        '  WriteRegStr HKCU "Software\\Classes\\.winc-project" "" "winc.WINC-PROJECT"\n',
        '  ReadRegStr $0 HKCU "Software\\Classes\\.winc-project" ""\n' +
          '  StrCmp $0 "" 0 +2\n' +
          '    WriteRegStr HKCU "Software\\Classes\\.winc-project" "" "alula.WINC-PROJECT"\n',
        1,
      ],
    ],
  },
  {
    from: "installer.wxs",
    to: "installer.wxs",
    rules: [
      ['UpgradeCode="00FDC6A5-D527-59AE-B4A5-E051B25222F3"', 'UpgradeCode="26B66537-1937-5717-84ED-B8671A809CDD"', 1],
      // MSI 只比较版本号的前三段，同一版本的第 1、2 次构建在它看来相同。`AllowDowngrades` 允许任何
      // 版本互相替换，包括相同的版本；少了它，两次构建会各装一份。它与 `AllowSameVersionUpgrades`
      // 不能同时写，WiX 会报错。
      ['<MajorUpgrade AllowDowngrades="yes"', '<MajorUpgrade AllowDowngrades="yes"', 1],
      ['Manufacturer="DEEIX"', 'Manufacturer="Alula"', 1],
      ['<Directory Id="INSTALLFOLDER" Name="winc">', '<Directory Id="INSTALLFOLDER" Name="alula">', 1],
      ["Software\\DEEIX\\winc\\MSI", "Software\\Alula\\MSI", 2],
      // 与 crates/winc-app 设置的 AppUserModelID 一致。
      ['Value="DEEIX.Winc"', 'Value="Alula.Alula"', 1],
    ],
  },
  {
    from: "verify.ps1",
    to: "verify.ps1",
    rules: [["HKCU:\\Software\\DEEIX\\winc", "HKCU:\\Software\\Alula", 1]],
  },
  { from: "portable-data-readme.txt", to: "portable-data-readme.txt", rules: [] },
  { from: "winc", to: "alula", rules: [] },
  { from: "winc.cmd", to: "alula.cmd", rules: [] },
];

// 含 winc 或 deeix 的完整名称，连同以 `.`、`-` 相连的部分。
const namePattern = /(?:\w+[.-])*\w*(?:winc|deeix)\w*(?:[.-]\w+)*/gi;

function brand({ from, rules }, source, used, errors) {
  const crlf = source.includes("\r\n");
  const text = source.replaceAll("\r\n", "\n");
  const lineOf = (index) => text.slice(0, index).split("\n").length;

  // 先找出各条规则在原文中的位置，规则替换后的文字不再参与名称替换。
  const spans = [];
  for (const [original, replacement, count] of rules) {
    let found = 0;
    for (let at = text.indexOf(original); at >= 0; at = text.indexOf(original, at + original.length)) {
      spans.push({ start: at, end: at + original.length, replacement });
      found += 1;
    }
    if (found !== count) errors.push(`${from}：原文应出现 ${count} 次，实际 ${found} 次：${original.trim()}`);
  }
  spans.sort((a, b) => a.start - b.start);

  let output = "";
  let position = 0;
  const copyRenamed = (end) => {
    const start = position;
    output += text.slice(start, end).replace(namePattern, (name, offset) => {
      if (Object.hasOwn(renamed, name)) {
        used.add(name);
        return renamed[name];
      }
      if (kept.has(name)) used.add(name);
      else errors.push(`${from}:${lineOf(start + offset)}：未列出的名称 ${name}，请在 brand.mjs 中写明是否改名`);
      return name;
    });
  };
  for (const { start, end, replacement } of spans) {
    if (start < position) {
      errors.push(`${from}:${lineOf(start)}：两条替换规则重叠`);
      continue;
    }
    copyRenamed(start);
    output += replacement;
    position = end;
  }
  copyRenamed(text.length);
  return crlf ? output.replaceAll("\n", "\r\n") : output;
}

const directory = dirname(fileURLToPath(import.meta.url));
if (process.argv.length !== 3) {
  console.error("用法：node release/windows/brand.mjs <输出目录>");
  process.exit(2);
}
const outputDirectory = resolve(process.argv[2]);
if (outputDirectory === directory) {
  console.error("输出目录不能是 release/windows：会覆盖上游原文");
  process.exit(2);
}

// 先删除上一次的结果：出错后不会误用旧文件。
for (const { to } of files) rmSync(join(outputDirectory, to), { force: true });

const used = new Set();
const errors = [];
const outputs = files.map((file) => [file.to, brand(file, readFileSync(join(directory, file.from), "utf8"), used, errors)]);
for (const name of [...Object.keys(renamed), ...kept]) {
  if (!used.has(name)) errors.push(`brand.mjs：上游的脚本中已没有 ${name}，请删除这一项或改为新的名称`);
}
if (errors.length > 0) {
  console.error(errors.join("\n"));
  process.exit(1);
}
mkdirSync(outputDirectory, { recursive: true });
for (const [name, text] of outputs) writeFileSync(join(outputDirectory, name), text);
