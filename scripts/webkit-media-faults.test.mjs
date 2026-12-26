import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { runInNewContext } from "node:vm";

const script = readFileSync(new URL("../crates/ardia-webkit/assets/webkit/page_media.js", import.meta.url), "utf8");

function legacyFaults(code, systemCode, hostname = "tv.youtube.com") {
  class WebKitMediaKeyError {
    get code() {
      return code;
    }
  }
  if (systemCode !== undefined) Object.defineProperty(WebKitMediaKeyError.prototype, "systemCode", { get: () => systemCode });
  class WebKitMediaKeySession extends EventTarget {
    get error() {
      return new WebKitMediaKeyError();
    }
  }
  class WebKitMediaKeys {
    createSession() {
      return new WebKitMediaKeySession();
    }
  }
  const document = new EventTarget();
  const faults = [];
  document.addEventListener("ardia:media-fault", (event) => faults.push(event.detail));
  runInNewContext(script, {
    window: { WebKitMediaKeys, WebKitMediaKeySession, WebKitMediaKeyError },
    WebKitMediaKeySession,
    WebKitMediaKeyError,
    document,
    location: { protocol: "https:", hostname },
    EventTarget,
    Event,
    CustomEvent,
    DOMException,
    MouseEvent: class {},
    HTMLMediaElement: class {
      play() {}
    },
    MediaError: class {},
    Node: class {
      get isConnected() {
        return true;
      }
    },
    Navigator: class {},
    navigator: {},
    ARDIA_APP_BADGE: undefined,
  });
  const session = new WebKitMediaKeys().createSession();
  session.dispatchEvent(new Event("webkitkeyerror"));
  return faults;
}

test("WebKit reports a domain error with the HDCP system code as an output fault", () => {
  assert.deepEqual(legacyFaults(6, 1212433232), ["eme_legacy_key_error_output"]);
});

test("other domain errors keep their category even without a systemCode getter", () => {
  for (const systemCode of [undefined, 0, 1212433233]) {
    assert.deepEqual(legacyFaults(6, systemCode), ["eme_legacy_key_error_domain"]);
  }
});

test("a system code alone cannot reclassify another error or start watching a site", () => {
  assert.deepEqual(legacyFaults(4, 0), ["eme_legacy_key_error_output"]);
  assert.deepEqual(legacyFaults(2, 1212433232), ["eme_legacy_key_error_client"]);
  assert.deepEqual(legacyFaults(6, 1212433232, "tv.youtube.com.example.org"), []);
});
