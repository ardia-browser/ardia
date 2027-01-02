const MAC_ASSETS = { dmg: /\.dmg$/, zip: /(?<!-symbols)\.zip$/, feed: /^appcast(?:-x86_64)?\.xml$/ };

export type Asset = { name: string; downloads: number };

export function downloadsOf(assets: readonly Asset[], kind: keyof typeof MAC_ASSETS): number {
  if (!Object.hasOwn(MAC_ASSETS, kind)) throw new Error(`unknown asset kind: ${kind}`);
  return assets.reduce((sum, a) => sum + (MAC_ASSETS[kind].test(a.name) ? a.downloads : 0), 0);
}
