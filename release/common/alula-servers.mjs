// 沿用以前发布的 macOS 服务程序，免得每次发布都要一台 macOS 构建机。
//
// 决定程序内容的东西（下面叫 inputs，即指纹）全部没变时，从本仓库以前的正式 Release 取出两个程序，
// 核对 SHA-256 后使用；有一项变了、找不到可以沿用的、拿不准或核对不过，就重新构建。
//
//   node release/common/alula-servers.mjs inputs
//     输出当前提交的指纹。
//   node release/common/alula-servers.mjs reuse --out <目录>
//     能沿用时把程序放进目录。给 GitHub Actions 输出：reuse（true 或 false）、inputs（拿不准时为空）、
//     from（程序是哪个 Release 构建的，重新构建时为空）。
//   node release/common/alula-servers.mjs record --dir <服务程序> --out <发布文件> --tag <标签>
//     把环境变量 SERVER_INPUTS、SERVER_FROM 和程序的 SHA-256 写成 remote-servers.json，随 Release
//     保存，供以后的发布比较。没有指纹时不写，下一次发布会重新构建。
//
// 指纹只看提交里的内容，不看没有提交的改动。
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { appendFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { serverAsset } from "./servers.mjs";

export const systems = ["Darwin-arm64", "Darwin-x86_64"];
export const recordName = "remote-servers.json";
const targets = ["aarch64-apple-darwin", "x86_64-apple-darwin"];
const workflow = ".github/workflows/alula-build.yml";
// 只在最近几个有记录的 Release 里找。
const searched = 10;

export const sha256 = (bytes) => createHash("sha256").update(bytes).digest("hex");

function sorted(inputs) {
  return JSON.stringify(Object.entries(inputs).sort(([a], [b]) => (a < b ? -1 : 1)));
}
export const sameInputs = (a, b) => sorted(a) === sorted(b);

/// 两份指纹里不同的项。
export const changes = (a, b) =>
  [...new Set([...Object.keys(a), ...Object.keys(b)])].filter((name) => a[name] !== b[name]).sort();

// ---- 指纹 ----

const withoutComments = (text) =>
  text.split(/\r?\n/).filter((line) => line.trim() && !line.trim().startsWith("#")).map((line) => line.trimEnd()).join("\n");

/// 根 Cargo.toml 去掉与发布构建无关的几节：依赖的版本和功能另从依赖树取，检查规则和 dev 配置不影响
/// 程序。`profile.*.package.<名字>` 只对那个包有效，包不在 `names`（服务程序用到的包）里时也去掉。
/// 其余的都算，包括以后新增的节和 `"*"` 这样不是单个名字的。
export function buildSettings(manifest, names) {
  let kept = true;
  return withoutComments(manifest).split("\n").filter((line) => {
    const section = /^\[+([^\]]+)\]+/.exec(line)?.[1];
    if (section) {
      const only = /^profile\.[\w-]+\.package\."?([\w-]+)"?$/.exec(section)?.[1];
      kept = !/^(workspace\.dependencies|workspace\.lints|profile\.dev)(\.|$)/.test(section) && (!only || names.has(only));
    }
    return kept;
  }).join("\n");
}

/// 工作流里决定怎样构建的部分：顶层的 env 和 servers 任务（用哪种机器、哪些步骤）。
export function buildJob(yaml) {
  const lines = withoutComments(yaml).split("\n");
  const block = (header, indent) => {
    const start = lines.indexOf(header);
    if (start < 0) throw new Error(`${workflow} 里没有 ${header.trim()}`);
    const length = lines.slice(start + 1).findIndex((line) => !line.startsWith(`${indent} `));
    return lines.slice(start, length < 0 ? undefined : start + 1 + length);
  };
  return [...block("env:", ""), ...block("  servers:", "  ")].join("\n");
}

/// 由 `cargo tree` 的输出和 Cargo.lock 得到用到的包：外部包连同功能、来源和校验和，工作区的 crate
/// 只取名字和功能。
export function usedPackages(tree, lock) {
  const locked = new Map();
  for (const entry of lock.replaceAll("\r", "").split("[[package]]").slice(1)) {
    const field = (name) => new RegExp(`^${name} = "(.*)"$`, "m").exec(entry)?.[1] ?? "";
    const id = `${field("name")} ${field("version")}`;
    if (!locked.has(id)) locked.set(id, []);
    locked.get(id).push(`${field("source")} ${field("checksum")}`.trim());
  }
  const crates = new Set();
  const packages = new Set();
  for (const line of tree.split(/\r?\n/).filter(Boolean)) {
    const [name, version, features] = line.split("|");
    const id = `${name} ${version?.replace(/^v/, "")}`;
    const found = locked.get(id);
    if (features === undefined || !found) throw new Error(`Cargo.lock 里没有 ${id}`);
    if (found.includes("")) crates.add(name);
    packages.add(`${id} ${found.join(" ")} ${features}`.trimEnd());
  }
  return { crates: [...crates].sort(), packages: [...packages].sort() };
}

/// 算出 `root` 当前提交的指纹：每一项的名称和 SHA-256。
///
/// 无法确定程序由哪些文件构建时抛出错误。
export function currentInputs(root) {
  const run = (command, args, input = "") =>
    execFileSync(command, args, { cwd: root, input, encoding: "utf8", maxBuffer: 1 << 28, stdio: ["pipe", "pipe", "inherit"] });
  const file = (path) => run("git", ["show", `HEAD:${path}`]);
  const blobs = (...paths) => {
    const list = run("git", ["ls-tree", "-r", "HEAD", "--", ...paths]).trim();
    if (!list) throw new Error(`提交里没有 ${paths.join("、")}`);
    return list;
  };

  // 每个目标分别取：依赖和功能都可能不同。`{p}` 里带本机路径，只留名字和版本。
  const trees = targets.map((target) =>
    run("cargo", ["tree", "--locked", "-p", "winc-server", "--target", target, "-e", "normal,build", "--prefix", "none", "-f", "{p}|{f}|"])
      .replace(/^(\S+) (v\S+)[^|\n]*\|/gm, "$1|$2|"));
  const lock = file("Cargo.lock");
  const used = trees.map((tree) => usedPackages(tree, lock));

  const inputs = {
    format: "1",
    "Cargo.toml": sha256(buildSettings(file("Cargo.toml"), new Set(used.flatMap(({ packages }) => packages.map((entry) => entry.split(" ")[0]))))),
    ".cargo, rust-toolchain.toml": sha256(blobs(".cargo", "rust-toolchain.toml")),
    // `cargo xtask server` 怎样调用 cargo。
    xtask: sha256(blobs("xtask/src/main.rs", "xtask/src/server.rs")),
    [workflow]: sha256(buildJob(file(workflow))),
  };
  targets.forEach((target, i) => { inputs[`packages ${target}`] = sha256(used[i].packages.join("\n")); });
  for (const name of new Set(used.flatMap(({ crates }) => crates))) {
    const directory = `crates/${name}`;
    // tests/ 是单独的测试程序，不进服务程序；引用它的写法由 selfContained 拦下。
    const sources = blobs(directory).split("\n").filter((line) => !line.includes(`\t${directory}/tests/`));
    for (const path of sources.map((line) => line.split("\t")[1])) {
      if (path === `${directory}/build.rs`) throw new Error(`${path} 可能用到别的文件`);
    }
    // 一次读出整个 crate：逐个文件启动 git 在 Windows 上很慢。
    const text = sources.filter((line) => /\.(rs|toml)$/.test(line)).map((line) => line.split(/\s/)[2]);
    selfContained(directory, run("git", ["cat-file", "--batch"], `${text.join("\n")}\n`));
    inputs[directory] = sha256(sources.join("\n"));
  }
  return inputs;
}

/// 源码可能用到 crate 目录以外的文件或构建时的环境变量时抛出错误：指纹没有把它们算进去。
export function selfContained(path, text) {
  const found = /^build\s*=.*/m.exec(text) ??
    /\b(include|include_str|include_bytes|env|option_env)\s*!|#!?\s*\[[^\]]*\bpath\s*=/.exec(text);
  if (found) throw new Error(`${path} 里有 ${found[0].trim()}，可能用到指纹以外的内容`);
}

// ---- 沿用 ----

const releaseVersion = (tag) => /^alula-v(\d+\.\d+\.\d+)-\d+$/.exec(tag)?.[1];

/// 本仓库的 Release，经 `gh` 访问。
export function githubReleases(repository) {
  const gh = (args, options) => {
    for (let attempt = 1; ; attempt += 1) {
      try {
        return execFileSync("gh", args, { maxBuffer: 1 << 28, stdio: ["ignore", "pipe", "inherit"], timeout: 60_000, ...options });
      } catch (error) {
        if (attempt === 3) throw error;
      }
    }
  };
  return {
    list: () => JSON.parse(gh(["api", `repos/${repository}/releases?per_page=100`])),
    download(tag, name) {
      const directory = mkdtempSync(join(tmpdir(), "alula-servers-"));
      try {
        gh(["release", "download", tag, "--repo", repository, "--pattern", name, "--dir", directory, "--clobber"]);
        return readFileSync(join(directory, name));
      } finally {
        rmSync(directory, { recursive: true, force: true });
      }
    },
  };
}

/// 从 Release `tag` 下载 `name`，与同一个 Release 的 SHA256SUMS 核对。
function download(releases, tag, name) {
  const sums = releases.download(tag, "SHA256SUMS").toString("utf8").split("\n");
  const expected = sums.map((line) => /^([0-9a-f]{64}) [ *](.+)$/.exec(line.trim())).find((match) => match?.[2] === name)?.[1];
  const bytes = releases.download(tag, name);
  if (!expected || sha256(bytes) !== expected) throw new Error(`${tag} 的 ${name} 与 SHA256SUMS 不符`);
  return bytes;
}

/// 找出可以沿用的程序。`seed` 是为没有记录的旧 Release 补的记录（alula-servers-seed.json）。
///
/// 返回 `{ from, servers: { 系统: 内容 } }`；没有指纹相同的 Release 时返回 `{ reason }`。下载失败或
/// 核对不过时抛出错误。
export function findServers({ inputs, releases, seed, upstream, source }) {
  // 接口按时间从新到旧返回；草稿、预发布和手机 App 的 Release 不用。
  const published = releases.list().filter((release) => !release.draft && !release.prerelease && releaseVersion(release.tag_name));
  const recorded = published.filter((release) => release.assets.some((asset) => asset.name === recordName)).slice(0, searched);
  let reason = "没有带记录的 Release";
  let match;
  for (const { tag_name: tag } of recorded) {
    const record = JSON.parse(download(releases, tag, recordName));
    if (sameInputs(record.inputs, inputs)) { match = { ...record, tag }; break; }
    if (tag === recorded[0].tag_name) reason = `与 ${tag} 相比变了：${changes(record.inputs, inputs).join("、")}`;
  }
  if (!match && seed && published.some((release) => release.tag_name === seed.tag)) {
    if (sameInputs(seed.inputs, inputs)) match = seed;
    else if (!recorded.length) reason = `与 ${seed.tag} 相比变了：${changes(seed.inputs, inputs).join("、")}`;
  }
  // 与 Winc v0.4.0 比对过两个 Darwin 目标，源码仅多了 #[cfg(windows)] 的 directory_id。
  // 只允许这次核对过的完整 Alula 指纹，不能由下载的记录指定其他仓库。
  if (!match && upstream && sameInputs(upstream.inputs, inputs)) {
    return verifiedServers(source, upstream, upstream.tag.slice(1), "DEEIX-AI/Winc@" + upstream.tag);
  }
  if (!match) return { reason };
  return verifiedServers(releases, match, releaseVersion(match.tag), match.from ?? match.tag);
}

function verifiedServers(releases, match, version, from) {
  const servers = {};
  for (const system of systems) {
    const bytes = download(releases, match.tag, serverAsset(version, system));
    const expected = match.servers[system];
    if (bytes.length !== expected?.size || sha256(bytes) !== expected.sha256) {
      throw new Error(`${match.tag} 的 ${system} 服务程序与记录不符`);
    }
    servers[system] = bytes;
  }
  return { tag: match.tag, from, servers };
}

/// 生成随 Release 保存的记录。
export function makeRecord({ inputs, from, directory }) {
  const servers = {};
  for (const system of systems) {
    const bytes = readFileSync(join(directory, `winc-server-${system}`));
    if (!bytes.length) throw new Error(`${system} 服务程序是空的`);
    servers[system] = { size: bytes.length, sha256: sha256(bytes) };
  }
  return { from, inputs, servers };
}

function reuse(root, out) {
  const output = { reuse: "false", inputs: "", from: "" };
  try {
    const inputs = currentInputs(root);
    output.inputs = JSON.stringify(inputs);
    const seedFile = fileURLToPath(new URL("alula-servers-seed.json", import.meta.url));
    const seed = existsSync(seedFile) ? JSON.parse(readFileSync(seedFile, "utf8")) : undefined;
    const upstream = JSON.parse(readFileSync(new URL("alula-servers-winc-040.json", import.meta.url), "utf8"));
    const found = findServers({
      inputs, releases: githubReleases(process.env.GITHUB_REPOSITORY || "bitdan/Alula"), seed,
      upstream, source: githubReleases("DEEIX-AI/Winc"),
    });
    if (found.servers) {
      mkdirSync(out, { recursive: true });
      for (const [system, bytes] of Object.entries(found.servers)) {
        writeFileSync(join(out, `winc-server-${system}`), bytes);
        console.log(`${system} ${bytes.length} ${sha256(bytes)}`);
      }
      Object.assign(output, { reuse: "true", from: found.from });
      console.log(`沿用 ${found.tag} 的 macOS 服务程序（由 ${found.from} 构建）`);
    } else {
      console.log(`::notice::要用 macOS 构建机重新构建服务程序。${found.reason}`);
    }
  } catch (error) {
    console.log(`::warning::要用 macOS 构建机重新构建服务程序。${error.message.replace(/\s*\n\s*/g, " ")}`);
  }
  if (process.env.GITHUB_OUTPUT) {
    appendFileSync(process.env.GITHUB_OUTPUT, Object.entries(output).map(([name, value]) => `${name}=${value}\n`).join(""));
  }
}

function main() {
  const root = fileURLToPath(new URL("../..", import.meta.url));
  const [command, ...args] = process.argv.slice(2);
  const value = (flag) => {
    const found = args.includes(flag) ? args[args.indexOf(flag) + 1] : undefined;
    if (!found) throw new Error(`missing ${flag}`);
    return found;
  };
  if (command === "inputs") {
    console.log(JSON.stringify(currentInputs(root), null, 2));
  } else if (command === "reuse") {
    reuse(root, value("--out"));
  } else if (command === "record") {
    const [directory, out, tag] = [value("--dir"), value("--out"), value("--tag")];
    if (!process.env.SERVER_INPUTS) {
      console.log("::warning::这次没有算出服务程序的指纹，不保存记录，下一次发布会重新构建");
      return;
    }
    const record = makeRecord({ inputs: JSON.parse(process.env.SERVER_INPUTS), from: process.env.SERVER_FROM || tag, directory });
    writeFileSync(join(out, recordName), `${JSON.stringify(record, null, 2)}\n`, { flag: "wx" });
    console.log(JSON.stringify(record, null, 2));
  } else {
    throw new Error("usage: alula-servers.mjs inputs|reuse|record");
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try { main(); } catch (error) { console.error(error.message); process.exitCode = 1; }
}
