(() => {
  if (window.__ardiaPasswords || window !== window.top || location.protocol !== "https:") return;
  const apply = Reflect.apply;
  ARDIA_CALLBACKS
  ARDIA_FIELD_PROVIDER
  window.__ardiaPasswords = fieldProviderKit({
    document, guard, later, onReady, apply, setTimeout, addEventListener, requestAnimationFrame,
    isTop: true,
    revealed: () => null,
    addListener: EventTarget.prototype.addEventListener,
    intrinsics: fieldProviderIntrinsics(window),
    send(kind, data) {
      if (kind === "fieldProvider") window.__ardia.requestPasswords(data);
    },
  });
})();
