(() => {
  const credential = globalThis.PublicKeyCredential;
  const container = globalThis.CredentialsContainer?.prototype;
  if (!credential || typeof container?.get !== "function") return;

  if (typeof credential.isConditionalMediationAvailable === "function") {
    credential.isConditionalMediationAvailable = async function isConditionalMediationAvailable() {
      return false;
    };
  }
  const capabilities = credential.getClientCapabilities;
  if (typeof capabilities === "function") {
    credential.getClientCapabilities = async function getClientCapabilities() {
      const supported = await Reflect.apply(capabilities, this, arguments);
      return { ...supported, conditionalGet: false };
    };
  }

  const original = container.get;
  container.get = {
    get(options) {
      if (options?.mediation === "conditional" && options.publicKey != null) {
        return Promise.reject(new DOMException("Passkey autofill is unavailable.", "NotSupportedError"));
      }
      return Reflect.apply(original, this, arguments);
    },
  }.get;
})();
