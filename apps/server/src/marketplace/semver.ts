export const SUPPORTED_PLATFORMS = [
  "macos-arm64",
  "macos-x64",
  "linux-x64",
  "linux-arm64",
  "linux-x64-standalone",
  "windows-x64",
  "windows-arm64",
  "installer",
] as const;

export const MAX_MANIFEST_VERSION = 3;

export function isPluginSlug(value: string): boolean {
  return /^[a-z0-9][a-z0-9-]{0,39}$/.test(value);
}

export function isSemver(value: string): boolean {
  const dash = value.indexOf("-");
  const core = dash === -1 ? value : value.slice(0, dash);
  const pre = dash === -1 ? null : value.slice(dash + 1);
  const parts = core.split(".");
  if (parts.length !== 3 || !parts.every((p) => /^(?:0|[1-9][0-9]{0,5})$/.test(p))) return false;
  if (pre === null) return true;
  if (!/^[A-Za-z0-9.-]{1,40}$/.test(pre)) return false;
  return pre.split(".").every((id) => id !== "" && (!/^[0-9]+$/.test(id) || id === "0" || !id.startsWith("0")));
}

export function isSha256(value: string): boolean {
  return /^[0-9a-f]{64}$/.test(value);
}

export function isGitHubRepo(value: string): boolean {
  return /^[A-Za-z0-9-]{1,39}\/[A-Za-z0-9._-]{1,100}$/.test(value);
}

export const PLUGIN_FOLDER_PLATFORMS: ReadonlySet<string> = new Set([
  "macos-arm64",
  "macos-x64",
  "linux-x64",
  "linux-arm64",
  "windows-x64",
  "windows-arm64",
]);

export function isOfficialVersion(value: string): boolean {
  return /^[0-9]{1,4}\.[0-9]{1,4}\.[0-9]{1,4}(-[a-z]{1,16}\.[0-9]{1,4})?$/.test(value);
}

export function isArtifactFileName(value: string): boolean {
  return /^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$/.test(value);
}

export function isPrintableExample(value: string): boolean {
  const length = [...value].length;
  return length > 0 && length <= 120 && /^(?:[^\p{C}\p{Z}]| )+$/u.test(value);
}

const GITHUB_RELEASE_DOWNLOAD = /^https:\/\/github\.com\/[A-Za-z0-9-]+\/[A-Za-z0-9._-]+\/releases\/download\/[A-Za-z0-9._-]+$/;
const GITHUB_RELEASE_PAGE = /^(https:\/\/github\.com\/[A-Za-z0-9-]+\/[A-Za-z0-9._-]+\/releases)\/tag\/([A-Za-z0-9._-]+)\/?$/;

export function githubReleaseDownloadBase(value: string | null | undefined): string | null {
  if (!value) return null;
  if (GITHUB_RELEASE_DOWNLOAD.test(value)) return value;
  const page = GITHUB_RELEASE_PAGE.exec(value);
  return page ? `${page[1]}/download/${page[2]}` : null;
}

export function compareVersions(a: string, b: string): number {
  const split = (v: string): [number[], string] => {
    const idx = v.indexOf("-");
    const core = idx === -1 ? v : v.slice(0, idx);
    const pre = idx === -1 ? "" : v.slice(idx + 1);
    return [core.split(".").map((n) => Number.parseInt(n, 10) || 0), pre];
  };
  const [ax, ap] = split(a);
  const [bx, bp] = split(b);
  for (let i = 0; i < 3; i += 1) {
    const diff = (ax[i] ?? 0) - (bx[i] ?? 0);
    if (diff !== 0) return diff < 0 ? -1 : 1;
  }
  if (ap === bp) return 0;
  if (!ap) return 1;
  if (!bp) return -1;
  const p = ap.split(".");
  const q = bp.split(".");
  const len = Math.min(p.length, q.length);
  const isDigits = (s: string) => /^[0-9]+$/.test(s);
  for (let i = 0; i < len; i += 1) {
    const m = p[i];
    const n = q[i];
    if (m === n) continue;
    const md = isDigits(m);
    const nd = isDigits(n);
    if (md && nd) {
      const diff = Number.parseInt(m, 10) - Number.parseInt(n, 10);
      return diff < 0 ? -1 : 1;
    }
    if (md) return -1;
    if (nd) return 1;
    return m < n ? -1 : 1;
  }
  if (p.length === q.length) return 0;
  return p.length < q.length ? -1 : 1;
}

export type ResolvableArtifact = {
  platform: string;
  file: string;
  downloadUrl: string;
  sha256: string;
  sizeBytes: number;
};

export type ResolvableRelease = {
  id: string;
  version: string;
  manifestVersion: number;
  requires: string | null;
  maxArdia: string | null;
  changelog: string;
  sourceType: string;
  sourceRef: string | null;
  releaseUrl: string | null;
  publishedAt: string | null;
  artifacts: Record<string, ResolvableArtifact>;
};

export type ResolutionResult =
  | { status: "compatible"; release: ResolvableRelease; artifact: ResolvableArtifact }
  | { status: "needs_newer_ardia"; minArdia: string | null; minManifest: number }
  | { status: "unsupported" };

export function resolveCompatibleRelease(
  releases: ResolvableRelease[],
  opts: {
    platform: string;
    appVersion?: string | null;
    maxManifestVersion?: number;
    revokedShas?: Set<string>;
  },
): ResolutionResult {
  const maxManifest = opts.maxManifestVersion ?? MAX_MANIFEST_VERSION;
  const revoked = opts.revokedShas ?? new Set<string>();
  const platformCandidates: { release: ResolvableRelease; artifact: ResolvableArtifact }[] = [];

  for (const release of releases) {
    const artifact = release.artifacts[opts.platform];
    if (!artifact) continue;
    if (revoked.has(artifact.sha256)) continue;
    platformCandidates.push({ release, artifact });
  }

  if (platformCandidates.length === 0) {
    return { status: "unsupported" };
  }

  const compatible = platformCandidates.filter(({ release }) => {
    if (release.manifestVersion > maxManifest) return false;
    if (opts.appVersion && release.requires && compareVersions(opts.appVersion, release.requires) < 0) {
      return false;
    }
    if (opts.appVersion && release.maxArdia && compareVersions(opts.appVersion, release.maxArdia) > 0) {
      return false;
    }
    return true;
  });

  if (compatible.length === 0) {
    let minArdia: string | null = null;
    let minManifest = Infinity;
    for (const { release } of platformCandidates) {
      if (release.manifestVersion < minManifest) minManifest = release.manifestVersion;
      if (release.requires && (!minArdia || compareVersions(release.requires, minArdia) < 0)) {
        minArdia = release.requires;
      }
    }
    return {
      status: "needs_newer_ardia",
      minArdia,
      minManifest: Number.isFinite(minManifest) ? minManifest : maxManifest + 1,
    };
  }

  compatible.sort((a, b) => compareVersions(b.release.version, a.release.version));
  return {
    status: "compatible",
    release: compatible[0].release,
    artifact: compatible[0].artifact,
  };
}
