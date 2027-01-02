import assert from "node:assert/strict";
import { test } from "node:test";
import { files, read } from "../../../scripts/lib/gpui-source.mjs";

const bareDownloaderCalls = (source) => [...source.matchAll(/\bHttpFilterListDownloader\s*\(\s*\)/g)].map(([found]) => found);

const alwaysOnlineUses = (source) => [...source.matchAll(/\balwaysOnline\b/g)].map(([found]) => found);

const downloaderDefaultNetwork = (source) =>
  /\b(?:class\s+HttpFilterListDownloader(?:\s+internal\s+constructor)?|constructor)\s*\([^)]*\bnetwork\s*:\s*NetworkStatus\s*=/.test(source);

test("Android filter-list downloaders always pass real NetworkStatus (#20899)", () => {
  assert.equal(bareDownloaderCalls("FilterLists(dir, store, HttpFilterListDownloader())").length, 1);
  assert.equal(bareDownloaderCalls("FilterLists(dir, store, HttpFilterListDownloader(network))").length, 0);
  assert.equal(alwaysOnlineUses("HttpFilterListDownloader(NetworkStatus.alwaysOnline)").length, 1);
  assert.equal(alwaysOnlineUses("HttpFilterListDownloader(AndroidNetworkStatus(app))").length, 0);
  assert.equal(
    downloaderDefaultNetwork("class HttpFilterListDownloader(\n    private val network: NetworkStatus = NetworkStatus.alwaysOnline,\n)"),
    true,
  );
  assert.equal(
    downloaderDefaultNetwork("constructor(network: NetworkStatus = NetworkStatus.alwaysOnline)"),
    true,
  );
  assert.equal(
    downloaderDefaultNetwork("class HttpFilterListDownloader(\n    private val network: NetworkStatus,\n)"),
    false,
  );

  const downloaderFile = "mobile/shared/android/src/main/java/com/ardia/blocking/FilterListDownloader.kt";
  const downloaderSource = read(downloaderFile);
  assert.equal(
    downloaderDefaultNetwork(downloaderSource),
    false,
    `${downloaderFile} must require an explicit NetworkStatus parameter with no default`,
  );
  assert.deepEqual(
    alwaysOnlineUses(downloaderSource),
    [],
    `${downloaderFile} must not provide an alwaysOnline NetworkStatus fallback`,
  );

  const sources = [
    ...files("apps/android/app/src/main", (path) => path.endsWith(".kt")),
    ...files("mobile/shared/android/src/main", (path) => path.endsWith(".kt")),
  ];
  assert.ok(sources.length > 100);
  const violations = sources.flatMap((path) => {
    const text = read(path);
    return [
      ...bareDownloaderCalls(text).map((found) => `${path}: ${found}`),
      ...alwaysOnlineUses(text).map((found) => `${path}: ${found}`),
    ];
  });
  assert.deepEqual(violations, []);
});
