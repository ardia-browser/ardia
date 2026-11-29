type Over = { nativeEvent: { relatedTarget: EventTarget | null }; target: EventTarget };

export function hoverEntry() {
  let entered: object | null = null;
  const enters = (event: object) => {
    const fresh = event !== entered;
    entered = event;
    return fresh;
  };
  return {
    enters,
    entersByOver: ({ nativeEvent, target }: Over, node: Node | null) => !entered && !!nativeEvent.relatedTarget && !!node?.contains(target as Node) && enters(nativeEvent),
    left: () => void (entered = null),
  };
}
