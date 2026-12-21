import assert from "node:assert/strict";
import { test } from "node:test";
import { runInNewContext } from "node:vm";
import { functionBody, read } from "../lib/gpui-source.mjs";

const webkit = "crates/ardia-webkit";

test("every macOS WebKit frame gets the build's passkey policy before page scripts (#7026)", () => {
  const source = read(`${webkit}/src/page/macos/configuration.rs`);
  const body = functionBody(source, "configuration").replace(/\s+/g, " ");
  assert.ok(body.includes('let passkey_source = if crate::passkeys::entitled() { include_str!("../../../assets/webkit/passkeys.js") } else { HIDE_PASSKEYS };'),
    "only builds without the entitlement hide all passkeys");
  assert.ok(body.includes([
    "let passkeys = WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(",
    "WKUserScript::alloc(mtm), &NSString::from_str(passkey_source),",
    "WKUserScriptInjectionTime::AtDocumentStart, false, &WKContentWorld::pageWorld(mtm),",
    "); controller.addUserScript(&passkeys);",
  ].join(" ")), "apply the policy in the page world at document start, including subframes");
});

test("WebKit declines conditional passkey retrieval and forwards explicit sign-in and registration (#7026)", async () => {
  const script = read(`${webkit}/assets/webkit/passkeys.js`);
  runInNewContext(script, {});
  for (const hasCapabilities of [true, false]) {
    const calls = [];
    class CredentialsContainer {
      async get(...args) {
        calls.push([this, ...args]);
        return "signed";
      }
      async create() { return "created"; }
    }
    class PublicKeyCredential {
      static async isConditionalMediationAvailable() { return true; }
    }
    if (hasCapabilities) {
      PublicKeyCredential.getClientCapabilities = async function () {
        assert.equal(this, PublicKeyCredential);
        return Object.freeze({ conditionalGet: true, conditionalCreate: true });
      };
    }
    const credentials = new CredentialsContainer();
    const create = credentials.create;
    runInNewContext(script, { CredentialsContainer, PublicKeyCredential, DOMException });
    assert.equal(await PublicKeyCredential.isConditionalMediationAvailable(), false);
    if (hasCapabilities) {
      const capabilities = await PublicKeyCredential.getClientCapabilities();
      assert.deepEqual({ ...capabilities }, { conditionalGet: false, conditionalCreate: true });
    } else {
      assert.equal(PublicKeyCredential.getClientCapabilities, undefined);
    }

    for (const mediation of ["conditional", "required", "optional", "silent", undefined]) {
      for (const kind of ["publicKey", "password"]) {
        const options = kind === "publicKey" ? { publicKey: {} } : { password: true };
        if (mediation) options.mediation = mediation;
        if (mediation === "conditional" && kind === "publicKey") {
          await assert.rejects(credentials.get(options), { name: "NotSupportedError" });
          assert.equal(calls.length, 0);
          continue;
        }
        assert.equal(await credentials.get(options, "extra"), "signed");
        const [receiver, forwarded, extra] = calls.shift();
        assert.equal(receiver, credentials);
        assert.equal(forwarded, options);
        assert.equal(extra, "extra");
      }
    }
    assert.equal(credentials.create, create);
    assert.equal(await credentials.create({ publicKey: {} }), "created");
  }
});
