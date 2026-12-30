// 运行：node --test release/common/alula-servers.test.mjs。不联网，也不用 Rust。
import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import {
  buildJob, buildSettings, changes, findServers, makeRecord, recordName, sameInputs, selfContained, sha256, systems, usedPackages,
} from "./alula-servers.mjs";

const workflow = readFileSync(new URL("../../.github/workflows/alula-build.yml", import.meta.url), "utf8");
const seed = JSON.parse(readFileSync(new URL("alula-servers-seed.json", import.meta.url), "utf8"));
const inputs = { format: "1", "crates/winc-server": "a", "packages x86_64-apple-darwin": "b" };

// 假的 Release：`files` 是文件名到内容，SHA256SUMS 自动生成。
function release(tag, files = {}, options = {}) {
  const version = /v(.*)-/.exec(tag)?.[1];
  const all = Object.fromEntries(systems.map((system) => [`winc-server-${version}-${system}`, Buffer.from(`${tag} ${system}`)]));
  for (const [name, content] of Object.entries(files)) all[name] = Buffer.from(content);
  const sums = Object.entries(all).map(([name, bytes]) => `${sha256(bytes)}  ${name}\n`).join("");
  return { tag_name: tag, draft: false, prerelease: false, files: { ...all, SHA256SUMS: Buffer.from(sums) }, ...options };
}

const serversOf = (tag) => Object.fromEntries(systems.map((system) => {
  const bytes = Buffer.from(`${tag} ${system}`);
  return [system, { size: bytes.length, sha256: sha256(bytes) }];
}));

function recorded(tag, recordInputs, options, from = tag) {
  return release(tag, { [recordName]: JSON.stringify({ from, inputs: recordInputs, servers: serversOf(tag) }) }, options);
}

function find(releases, options = {}) {
  const downloads = [];
  const source = {
    list: () => releases.map((entry) => ({ ...entry, assets: Object.keys(entry.files).map((name) => ({ name })) })),
    download(tag, name) {
      downloads.push(`${tag}/${name}`);
      const bytes = releases.find((entry) => entry.tag_name === tag)?.files[name];
      if (!bytes) throw new Error(`no ${name} in ${tag}`);
      return bytes;
    },
  };
  return { ...findServers({ inputs, releases: source, ...options }), downloads };
}

test("the newest release with the same inputs supplies both programs", () => {
  const found = find([
    recorded("alula-v1.0.3-1", { ...inputs, "crates/winc-server": "changed" }),
    recorded("alula-v1.0.2-1", inputs, {}, "alula-v1.0.0-4"),
    recorded("alula-v1.0.1-1", inputs),
  ]);
  assert.equal(found.tag, "alula-v1.0.2-1");
  assert.equal(found.from, "alula-v1.0.0-4");
  assert.deepEqual(Object.keys(found.servers), systems);
  assert.equal(String(found.servers["Darwin-arm64"]), "alula-v1.0.2-1 Darwin-arm64");
});

test("any changed, added or removed input means a rebuild, with the reason", () => {
  for (const other of [{ ...inputs, "crates/winc-server": "x" }, { ...inputs, "crates/new": "x" }, { format: "1" }, {}]) {
    const found = find([recorded("alula-v1.0.2-1", other)]);
    assert.equal(found.servers, undefined);
    assert.match(found.reason, /alula-v1\.0\.2-1/);
  }
  assert.match(find([recorded("alula-v1.0.2-1", { ...inputs, "crates/winc-server": "x" })]).reason, /crates\/winc-server$/);
  assert.equal(find([]).servers, undefined);
  assert.ok(sameInputs({ a: "1", b: "2" }, { b: "2", a: "1" }));
  assert.deepEqual(changes({ a: "1", b: "2" }, { b: "3", c: "4" }), ["a", "b", "c"]);
});

test("drafts, prereleases and other products are never used", () => {
  for (const entry of [
    recorded("alula-v1.0.2-1", inputs, { draft: true }),
    recorded("alula-v1.0.2-1", inputs, { prerelease: true }),
    recorded("mobile-v1.0.2-1", inputs),
    recorded("alula-v1.0.2-beta", inputs),
  ]) {
    const found = find([entry]);
    assert.equal(found.servers, undefined);
    assert.deepEqual(found.downloads, []);
  }
});

test("a file that does not match its checksums is refused", () => {
  const name = "winc-server-1.0.2-Darwin-x86_64";
  // 只换了程序。
  const replaced = recorded("alula-v1.0.2-1", inputs);
  replaced.files[name] = Buffer.from("something else");
  assert.throws(() => find([replaced]), /SHA256SUMS/);
  // 程序和 SHA256SUMS 都换了，记录没换。
  const resummed = release("alula-v1.0.2-1", {
    [recordName]: JSON.stringify({ inputs, servers: serversOf("alula-v1.0.2-1") }), [name]: "something else",
  });
  assert.throws(() => find([resummed]), /与记录不符/);
  // 只换了记录。
  const forged = recorded("alula-v1.0.2-1", {});
  forged.files[recordName] = recorded("alula-v1.0.2-1", inputs).files[recordName];
  assert.throws(() => find([forged]), /SHA256SUMS/);
  // 少了一个程序。
  const missing = recorded("alula-v1.0.2-1", inputs);
  delete missing.files[name];
  assert.throws(() => find([missing]), /no winc-server/);
});

test("an old release without a record is used through the seed only", () => {
  const old = release("alula-v1.0.0-1");
  const known = { tag: "alula-v1.0.0-1", inputs, servers: serversOf("alula-v1.0.0-1") };
  assert.equal(find([old]).servers, undefined);
  assert.equal(find([old], { seed: known }).from, "alula-v1.0.0-1");
  // 较新的 Release 没有记录（记录功能合入前发布的）时照样可用；有记录但不同的也不妨碍。
  assert.equal(find([release("alula-v1.0.1-1"), old], { seed: known }).tag, "alula-v1.0.0-1");
  assert.equal(find([recorded("alula-v1.0.1-1", {}), old], { seed: known }).tag, "alula-v1.0.0-1");
  assert.equal(find([old], { seed: { ...known, inputs: {} } }).servers, undefined);
  assert.equal(find([], { seed: known }).servers, undefined);
  assert.throws(() => find([old], { seed: { ...known, servers: serversOf("other") } }), /与记录不符/);
});

test("the committed seed is complete", () => {
  assert.match(seed.tag, /^alula-v\d+\.\d+\.\d+-\d+$/);
  assert.deepEqual(Object.keys(seed.servers), systems);
  for (const { size, sha256: sum } of Object.values(seed.servers)) {
    assert.ok(size > 1_000_000);
    assert.match(sum, /^[0-9a-f]{64}$/);
  }
  assert.ok(Object.keys(seed.inputs).includes("crates/winc-server"));
});

test("a record describes the files it was made from", (t) => {
  const directory = mkdtempSync(join(tmpdir(), "alula-servers-"));
  t.after(() => rmSync(directory, { recursive: true, force: true }));
  assert.throws(() => makeRecord({ inputs, from: "alula-v1.0.2-1", directory }));
  for (const system of systems) writeFileSync(join(directory, `winc-server-${system}`), `alula-v1.0.2-1 ${system}`);
  const record = makeRecord({ inputs, from: "alula-v1.0.2-1", directory });
  assert.deepEqual(record, { from: "alula-v1.0.2-1", inputs, servers: serversOf("alula-v1.0.2-1") });
  // 写出的记录下一次能沿用。
  assert.ok(find([release("alula-v1.0.2-1", { [recordName]: JSON.stringify(record) })]).servers);
});

test("only settings that shape the release build count", () => {
  const base = '[workspace]\nresolver = "3"\n[workspace.dependencies]\na = "1"\n[workspace.lints.rust]\nx = "deny"\n[profile.dev]\ndebug = 1\n[profile.dev.package."*"]\nopt-level = 2\n[profile.release]\nlto = "fat"\n';
  const names = new Set(["winc-server", "libc"]);
  const settings = (manifest) => buildSettings(manifest, names);
  const kept = settings(base);
  assert.equal(kept, '[workspace]\nresolver = "3"\n[profile.release]\nlto = "fat"');
  assert.equal(settings(base.replace('a = "1"', 'a = "2"\n# note').replaceAll("\n", "\r\n")), kept);
  assert.notEqual(settings(base.replace('"fat"', '"thin"')), kept);
  assert.notEqual(settings(`${base}[patch.crates-io]\na = { path = "a" }\n`), kept);
  // 单个包的设置：只有服务程序用到的包才算，拿不准是哪个包的都算。
  const own = (name) => settings(`${base}[profile.release.package.${name}]\nopt-level = "s"\n`);
  assert.equal(own("alula-host"), kept);
  assert.equal(own('"alula-host"'), kept);
  for (const name of ["winc-server", '"libc"', '"*"', '"libc@0.2.1"', "alula-host.other"]) assert.notEqual(own(name), kept);
});

test("the workflow job that builds the servers counts, the rest does not", () => {
  const job = buildJob(workflow);
  assert.match(job, /macos-26/);
  assert.match(job, /cargo xtask server/);
  assert.match(job, /CARGO_INCREMENTAL/);
  assert.doesNotMatch(job, /gh release create|Fetch console host|Choose the release tag/);
  assert.equal(buildJob(workflow.replace("    name: Release\n", "    name: Other\n").replaceAll("\n", "\r\n")), job);
  assert.notEqual(buildJob(workflow.replace("macos-26", "macos-27")), job);
  assert.throws(() => buildJob(workflow.replace("\n  servers:", "\n  renamed:")), /servers/);
});

test("packages carry their checksum and features", () => {
  const lock = 'version = 4\n\n[[package]]\nname = "libc"\nversion = "0.2.1"\nsource = "registry+x"\nchecksum = "abc"\n\n[[package]]\nname = "winc-server"\nversion = "0.0.0"\ndependencies = [\n "libc",\n]\n';
  const tree = "winc-server|v0.0.0||\nlibc|v0.2.1|default,std|\nlibc|v0.2.1|default,std| (*)\n";
  const used = usedPackages(tree, lock);
  assert.deepEqual(used, { crates: ["winc-server"], packages: ["libc 0.2.1 registry+x abc default,std", "winc-server 0.0.0"] });
  assert.notDeepEqual(usedPackages(tree, lock.replace("abc", "abd")), used);
  assert.notDeepEqual(usedPackages(tree.replaceAll("default,std", "std"), lock), used);
  assert.throws(() => usedPackages("other|v1.0.0||\n", lock), /other 1\.0\.0/);
});

test("sources that may read files or variables outside the crate are refused", () => {
  for (const text of [
    'include_str!("../../../VERSION")', "include!(concat!(1))", 'env!("X")', 'option_env! ("X")', '#[path = "../a.rs"]',
    '#[cfg_attr(\n    unix,\n    path = "a.rs"\n)]', '[package]\nbuild = "b.rs"\n',
  ]) assert.throws(() => selfContained("crates/a", text), /crates\/a/);
  selfContained("crates/a", 'let path = std::env::var("X");\n#[cfg(unix)]\nlet x = [path];\nconst PATH: &str = "x";\n');
});

test("upstream requires matching local inputs and both pinned hashes even with valid release checksums", () => {
  const tag = "v0.4.0";
  const upstream = { tag, inputs, servers: serversOf(tag) };
  const files = release(tag, Object.fromEntries(systems.map(system => [
    "winc-server-0.4.0-" + system, tag + " " + system,
  ]))).files;
  const source = { download(t, name) { assert.equal(t, tag); return files[name]; } };
  const found = find([], { upstream, source });
  assert.equal(found.from, "DEEIX-AI/Winc@v0.4.0");
  assert.deepEqual(Object.keys(found.servers), systems);
  assert.equal(find([], { upstream, inputs: { ...inputs, extra: "changed" } }).servers, undefined);
  assert.equal(find([recorded("alula-v0.4.0-1", inputs)], { upstream }).tag, "alula-v0.4.0-1");
  upstream.servers[systems[1]].sha256 = "wrong";
  assert.throws(() => find([], { upstream, source }), /与记录不符/);
});
