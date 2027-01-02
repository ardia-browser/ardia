(() => {
  const { apply, construct, defineProperty, getOwnPropertyDescriptor } = Reflect;
  const listen = EventTarget.prototype.addEventListener;
  const dispatch = EventTarget.prototype.dispatchEvent;
  const then = Promise.prototype.then;
  const Custom = CustomEvent;
  const doc = document;
  const live = new Set();
  const { add, delete: remove } = Set.prototype;
  const sizeOf = getOwnPropertyDescriptor(Set.prototype, "size").get;
  const note = (connection, open) => {
    const before = apply(sizeOf, live, []) > 0;
    apply(open ? add : remove, live, [connection]);
    const after = apply(sizeOf, live, []) > 0;
    if (before !== after) apply(dispatch, doc, [new Custom("ardia:live-connection", { detail: after ? "open" : "closed" })]);
  };
  const getter = (native, name) => getOwnPropertyDescriptor(native.prototype, name)?.get;
  const watch = (name, follow) => {
    const slot = getOwnPropertyDescriptor(window, name);
    const native = slot?.value;
    if (typeof native !== "function" || !slot.configurable) return;
    const onNew = follow(native);
    if (!onNew) return;
    const shown = new Proxy(native, {
      construct(target, args, newTarget) {
        const made = construct(target, args, newTarget === shown ? target : newTarget);
        try {
          onNew(made);
        } catch (e) {}
        return made;
      },
    });
    defineProperty(native.prototype, "constructor", { value: shown, writable: true, enumerable: false, configurable: true });
    defineProperty(window, name, { ...slot, value: shown });
  };
  watch("WebSocket", () => (socket) => {
    note(socket, true);
    apply(listen, socket, ["close", () => note(socket, false)]);
  });
  watch("WebTransport", (native) => {
    const closed = getter(native, "closed");
    return closed && ((transport) => {
      note(transport, true);
      const ended = () => note(transport, false);
      apply(then, apply(closed, transport, []), [ended, ended]);
    });
  });
  watch("RTCPeerConnection", (native) => {
    const stateOf = getter(native, "connectionState");
    const close = native.prototype.close;
    if (!stateOf || typeof close !== "function") return null;
    const settle = (peer) => note(peer, ["connecting", "connected", "disconnected"].includes(apply(stateOf, peer, [])));
    native.prototype.close = new Proxy(close, {
      apply(target, peer, args) {
        const result = apply(target, peer, args);
        note(peer, false);
        return result;
      },
    });
    return (peer) => apply(listen, peer, ["connectionstatechange", () => settle(peer)]);
  });
})();
