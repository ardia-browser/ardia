import { own, type ScopeOptions, type ScopeState, type SnapshotFile } from "./scopeState.ts";

export function snapshotPrefixes(state: ScopeState, options: ScopeOptions) {
  const disabled = options.disabledPrefixes ?? state.disabledPrefixes ?? options.omittedPrefixes;
  return {
    disabled,
    drop: options.dropPrefixes ?? options.omittedPrefixes ?? state.disabledPrefixes ?? [],
    localOmissions: options.snapshotOmittedPrefixes ?? disabled ?? [],
  };
}

export function snapshotCoverage(state: ScopeState, device: string, localOmissions: string[]) {
  const sources = Object.assign(Object.create(null), Object.fromEntries(Object.entries(state.omittedPrefixSources ?? {}).map(([prefix, writers]) => [prefix, [...writers]]))) as Record<string, string[]>;
  for (const [prefix, writers] of Object.entries(sources)) {
    if (localOmissions.includes(prefix) || !writers.includes(device)) continue;
    const remaining = writers.filter((writer) => writer !== device);
    if (remaining.length) sources[prefix] = remaining;
    else delete sources[prefix];
  }
  for (const prefix of localOmissions) sources[prefix] = [...new Set([...(own(sources, prefix) ?? []), device])].sort();
  return { sources, prefixes: Object.keys(sources).sort() };
}

export function snapshotDisabledPolicy(state: ScopeState, device: string, at: number, vv: Record<string, number>, prefixes: string[] | undefined, override: SnapshotFile["disabledPolicy"]) {
  if (override) return override;
  if (!prefixes) return state.disabledPolicy;
  if (state.disabledPolicy?.prefixes.join("\0") === prefixes.join("\0")) return state.disabledPolicy;
  const previous = state.disabledPolicy?.device === device ? state.disabledPolicy.seq + 1 : 0;
  return { device, at, seq: Math.max(vv[device] ?? 0, previous), prefixes: [...prefixes] };
}

export function saveSnapshotMetadata(state: ScopeState, sources: Record<string, string[]>, at: number, policy: SnapshotFile["disabledPolicy"]) {
  if (Object.keys(sources).length) state.omittedPrefixSources = sources;
  else delete state.omittedPrefixSources;
  state.snapshotAt = at;
  if (policy) state.disabledPolicy = { ...policy, prefixes: [...policy.prefixes] };
}
