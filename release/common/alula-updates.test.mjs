// 运行：node --test release/common/alula-updates.test.mjs。密钥每次临时生成。
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { randomBytes, verify } from "node:crypto";
import { mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { buildEnvironment, buildVersion, writeFeeds } from "./alula-updates.mjs";
import { publicKey, signingKey, verificationKey, verifyFeed } from "./update-signing.mjs";
import { workspaceVersion } from "./version.mjs";

const seed = randomBytes(32).toString("base64");
const key = signingKey({ WINC_UPDATE_PRIVATE_KEY: seed });
const packages = [
  "macos-arm64.dmg", "macos-x64.dmg", "windows-x64-setup.exe", "windows-x64.msi", "windows-arm64-setup.exe",
  "windows-arm64.msi", "linux-x64.deb", "linux-x64.tar.gz", "linux-arm64.deb", "linux-arm64.tar.gz",
];

function release(t, version = "0.3.1030") {
  const directory = mkdtempSync(join(tmpdir(), "alula-feeds-"));
  t.after(() => rmSync(directory, { recursive: true, force: true }));
  for (const name of packages) writeFileSync(join(directory, `Alula-${version}-${name}`), `package ${name}`);
  return directory;
}

function run(args, env = {}) {
  const inherited = { ...process.env };
  delete inherited.GITHUB_ENV;
  delete inherited.GITHUB_REPOSITORY;
  delete inherited.WINC_UPDATE_PRIVATE_KEY;
  return spawnSync(process.execPath, [fileURLToPath(new URL("alula-updates.mjs", import.meta.url)), ...args],
    { encoding: "utf8", env: { ...inherited, ...env } });
}

test("the tag number becomes the fourth part of the version", () => {
  assert.equal(buildVersion("alula-v0.3.1030-2", "0.3.1030"), "0.3.1030.2");
  for (const tag of ["", "alula-v0.3.1030", "alula-v0.3.1030-", "alula-v0.3.1030-0", "alula-v0.3.1030-x", "alula-v0.3.1031-1", "v0.3.1030", "mobile-1"]) {
    assert.throws(() => buildVersion(tag, "0.3.1030"));
  }
});

test("updates come from the latest release and servers from this one", () => {
  const environment = buildEnvironment({ tag: "alula-v0.3.1030-2", version: "0.3.1030", key: publicKey(key) });
  assert.deepEqual(environment, {
    WINC_BUILD_VERSION: "0.3.1030.2",
    WINC_SERVER_CHANNELS: "alula=https://github.com/bitdan/Alula/releases/download/alula-v0.3.1030-2",
    WINC_UPDATE_CHANNELS: "alula=https://github.com/bitdan/Alula/releases/latest/download",
    WINC_UPDATE_PUBLIC_KEY: publicKey(key),
  });
  const plain = buildEnvironment({ tag: "alula-v0.3.1030-2", version: "0.3.1030" });
  assert.deepEqual(Object.keys(plain), ["WINC_BUILD_VERSION", "WINC_SERVER_CHANNELS"]);
  assert.throws(() => buildEnvironment({ tag: "alula-v0.3.1030-2", version: "0.3.1030", key: "short" }));
});

test("every feed is signed and lists its platform's packages at this tag", (t) => {
  const directory = release(t);
  const files = writeFeeds({ tag: "alula-v0.3.1030-2", version: "0.3.1030", directory, key });
  assert.equal(files.length, 6);
  const verifying = verificationKey(publicKey(key));
  const other = verificationKey(publicKey(signingKey({ WINC_UPDATE_PRIVATE_KEY: randomBytes(32).toString("base64") })));
  const listed = [];
  for (const file of files) {
    const feed = readFileSync(join(directory, file), "utf8");
    assert.ok(verifyFeed(feed, verifying));
    assert.ok(!verifyFeed(feed, other));
    assert.ok(!verifyFeed(feed.replace("0.3.1030.2", "9.3.1030.2"), verifying));
    for (const [, url, length, attributes, signature] of feed.matchAll(/<enclosure url="([^"]+)" length="(\d+)" ([^>]*)sparkle:edSignature="([^"]+)"/g)) {
      const base = "https://github.com/bitdan/Alula/releases/download/alula-v0.3.1030-2/";
      assert.ok(url.startsWith(base));
      const name = url.slice(base.length);
      const bytes = readFileSync(join(directory, name));
      assert.equal(Number(length), bytes.length);
      assert.ok(verify(null, bytes, verifying, Buffer.from(signature, "base64")));
      assert.equal(attributes.includes('installer="nsis"'), name.endsWith("-setup.exe"));
      assert.equal(attributes.includes('installer="msi"'), name.endsWith(".msi"));
      listed.push(name.replace("Alula-0.3.1030-", ""));
    }
  }
  assert.deepEqual(listed.sort(), [...packages].sort());
});

test("a system that was not built has no feed, the others still need every package", (t) => {
  const directory = release(t);
  for (const arch of ["arm64", "x64"]) rmSync(join(directory, `Alula-0.3.1030-macos-${arch}.dmg`));
  const options = { tag: "alula-v0.3.1030-2", version: "0.3.1030", directory, key };
  assert.throws(() => writeFeeds(options), /macos-arm64\.dmg/);
  assert.throws(() => writeFeeds({ ...options, skip: "mac" }), /mac/);
  const files = writeFeeds({ ...options, skip: "macos" });
  assert.deepEqual(files, ["appcast-windows.xml", "appcast-windows-arm64.xml", "appcast-linux.xml", "appcast-linux-arm64.xml"]);
  rmSync(join(directory, "Alula-0.3.1030-windows-x64.msi"));
  assert.throws(() => writeFeeds({ ...options, skip: "macos" }), /windows-x64\.msi/);
});

test("a missing package stops the release before any feed is written", (t) => {
  const directory = release(t);
  rmSync(join(directory, "Alula-0.3.1030-linux-arm64.deb"));
  assert.throws(() => writeFeeds({ tag: "alula-v0.3.1030-2", version: "0.3.1030", directory, key }), /linux-arm64\.deb/);
  assert.ok(!readdirSync(directory).some((name) => name.endsWith(".xml")));
});

test("the command works without a key and never prints it", (t) => {
  const version = workspaceVersion();
  const tag = `alula-v${version}-3`;
  const none = run(["public-key"]);
  assert.deepEqual([none.status, none.stdout], [0, "\n"]);
  assert.equal(run(["public-key"], { WINC_UPDATE_PRIVATE_KEY: "" }).stdout, "\n");
  assert.equal(run(["config", "--tag", tag, "--public-key", ""]).stdout.includes("WINC_UPDATE"), false);
  const bad = run(["public-key"], { WINC_UPDATE_PRIVATE_KEY: "not-a-key" });
  assert.equal(bad.status, 1);
  assert.ok(!bad.stderr.includes("not-a-key"));

  const directory = release(t, version);
  const secret = { WINC_UPDATE_PRIVATE_KEY: seed };
  assert.equal(run(["public-key"], secret).stdout.trim(), publicKey(key));
  const args = ["feeds", "--tag", tag, "--dir", directory, "--public-key"];
  const wrong = run([...args, publicKey(signingKey({ WINC_UPDATE_PRIVATE_KEY: randomBytes(32).toString("base64") }))], secret);
  assert.equal(wrong.status, 1);
  const signed = run([...args, publicKey(key)], secret);
  assert.equal(signed.status, 0, signed.stderr);
  for (const { stdout, stderr } of [wrong, signed]) assert.ok(!`${stdout}${stderr}`.includes(seed));
});
