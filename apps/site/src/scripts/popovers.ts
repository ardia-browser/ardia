type Matchable = { matches(selector: string): boolean };

export function popoverChecks(root: Matchable) {
  let supported = false;
  try {
    root.matches(":popover-open");
    supported = true;
  } catch {}
  return {
    isPopoverOpen: (element: Matchable) => supported && element.matches(":popover-open"),
    inOpenPopover: (element: { closest(selector: string): unknown }) => supported && !!element.closest("[popover]:popover-open"),
  };
}
