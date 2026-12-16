import { own, putOwn, type OmissionPolicy, type ScopeOptions, type ScopeState, type SnapshotFile } from "./scopeState.ts";

export function snapshotPrefixes(state: ScopeState, options: ScopeOptions) {
  const disabled = options.disabledPrefixes ?? state.disabledPrefixes ?? options.omittedPrefixes;
  return {
    disabled,
    drop: options.dropPrefixes ?? options.omittedPrefixes ?? state.disabledPrefixes ?? [],
    localOmissions: options.snapshotOmittedPrefixes ?? disabled ?? [],
  };
}

export function snapshotOmissionPolicies(state: ScopeState, device: string, vv: Record<string, number>, localOmissions: string[], allow: boolean) {
  const policies = Object.assign(Object.create(null), state.omissionPolicies ?? {}) as Record<string, OmissionPolicy>;
  const previous = own(policies, device);
  const prefixes = [...new Set(localOmissions)].sort();
  if (allow && (!previous || previous.prefixes.length !== prefixes.length || previous.prefixes.some((prefix, index) => prefix !== prefixes[index]))) {
    putOwn(policies, device, { device, seq: Math.max(vv[device] ?? 0, (previous?.seq ?? 0) + 1), prefixes });
  }
  return policies;
}

export function snapshotCoverage(state: ScopeState, policies: Record<string, OmissionPolicy>) {
  const sources = Object.assign(Object.create(null), Object.fromEntries(Object.entries(state.omittedPrefixSources ?? {}).map(([prefix, writers]) => [prefix, [...writers]]))) as Record<string, string[]>;
  for (const [prefix, writers] of Object.entries(sources)) {
    const remaining = writers.filter((writer) => own(policies, writer) ? own(policies, writer)!.prefixes.includes(prefix) : true);
    if (remaining.length) sources[prefix] = remaining;
    else delete sources[prefix];
  }
  for (const [writer, policy] of Object.entries(policies)) for (const prefix of policy.prefixes) putOwn(sources, prefix, [...new Set([...(own(sources, prefix) ?? []), writer])].sort());
  return { sources, prefixes: Object.keys(sources).sort() };
}

export function snapshotDisabledPolicy(state: ScopeState, device: string, at: number, vv: Record<string, number>, prefixes: string[] | undefined, override: SnapshotFile["disabledPolicy"]) {
  if (override) return override;
  const proposed = !prefixes ? state.disabledPolicy : state.disabledPolicy?.prefixes.join("\0") === prefixes.join("\0") ? state.disabledPolicy : {
    device, at, seq: Math.max(vv[device] ?? 0, state.disabledPolicy?.device === device ? state.disabledPolicy.seq + 1 : 0), prefixes: [...prefixes],
  };
  const latest = Object.values(state.files).reduce<SnapshotFile["disabledPolicy"]>((current, file) => {
    const candidate = file.disabledPolicy;
    return candidate && (!current || newerDisabledPolicy(candidate, current)) ? candidate : current;
  }, state.disabledPolicy);
  return latest && proposed && newerDisabledPolicy(latest, proposed) ? latest : proposed;
}

function newerDisabledPolicy(incoming: NonNullable<SnapshotFile["disabledPolicy"]>, current: NonNullable<SnapshotFile["disabledPolicy"]>) {
  return incoming.at > current.at || incoming.at === current.at && (incoming.device === current.device ? incoming.seq > current.seq : incoming.device > current.device);
}

export function saveSnapshotMetadata(state: ScopeState, sources: Record<string, string[]>, omissionPolicies: Record<string, OmissionPolicy>, omittedKeys: string[], at: number, vv: Record<string, number>, policy: SnapshotFile["disabledPolicy"]) {
  if (Object.keys(sources).length) state.omittedPrefixSources = sources;
  else delete state.omittedPrefixSources;
  if (Object.keys(omissionPolicies).length) state.omissionPolicies = omissionPolicies;
  else delete state.omissionPolicies;
  if (omittedKeys.length) state.omittedKeys = omittedKeys;
  else delete state.omittedKeys;
  state.omittedKeyVv ??= {};
  state.omittedKeyAt ??= {};
  state.omittedPrefixVv ??= {};
  state.omittedPrefixAt ??= {};
  for (const key of omittedKeys) {
    const frontier = own(state.omittedKeyVv, key) ?? {};
    for (const [device, seq] of Object.entries(vv)) putOwn(frontier, device, Math.max(own(frontier, device) ?? 0, seq));
    putOwn(state.omittedKeyVv, key, frontier);
    putOwn(state.omittedKeyAt, key, Math.max(own(state.omittedKeyAt, key) ?? 0, at));
  }
  for (const prefix of Object.keys(sources)) {
    const frontier = own(state.omittedPrefixVv, prefix) ?? {};
    for (const [device, seq] of Object.entries(vv)) putOwn(frontier, device, Math.max(own(frontier, device) ?? 0, seq));
    putOwn(state.omittedPrefixVv, prefix, frontier);
    putOwn(state.omittedPrefixAt, prefix, Math.max(own(state.omittedPrefixAt, prefix) ?? 0, at));
  }
  state.snapshotAt = at;
  if (policy) state.disabledPolicy = { ...policy, prefixes: [...policy.prefixes] };
}
