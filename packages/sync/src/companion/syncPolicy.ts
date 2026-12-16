import { newerPolicy } from "../snapshotIngest.ts";
import type { ScopeState } from "../scopeState.ts";

export function disabledPolicyForScopes(appState: ScopeState | undefined, state: ScopeState) {
  const appPolicy = appState?.disabledPolicy, scopePolicy = state.disabledPolicy;
  const policy = appPolicy && scopePolicy ? newerPolicy(appPolicy, scopePolicy) ? appPolicy : scopePolicy : appPolicy ?? scopePolicy;
  const prefixes = policy?.prefixes ?? appState?.disabledPrefixes ?? state.disabledPrefixes ?? [];
  const disabledPolicy = policy && policy.prefixes.length === prefixes.length && policy.prefixes.every((prefix, index) => prefix === prefixes[index]) ? policy : undefined;
  return { disabledPrefixes: prefixes, disabledPolicy };
}
