type KnownEngine = { host: string; path: RegExp; keys: string[] };

const KNOWN_ENGINES: KnownEngine[] = [
  { host: "google.com", path: /^\/search$/, keys: ["q"] },
  { host: "bing.com", path: /^\/search$/, keys: ["q"] },
  { host: "duckduckgo.com", path: /^\/(?:html\/?)?$/, keys: ["q"] },
  { host: "ecosia.org", path: /^\/search$/, keys: ["q"] },
  { host: "brave.com", path: /^\/search$/, keys: ["q"] },
  { host: "kagi.com", path: /^\/search$/, keys: ["q"] },
  { host: "startpage.com", path: /^\/(?:sp|do)\/search$/, keys: ["query", "q"] },
  { host: "yahoo.com", path: /^\/search$/, keys: ["p"] },
  { host: "perplexity.ai", path: /^\/(?:search)?$/, keys: ["q"] },
  { host: "baidu.com", path: /^\/s$/, keys: ["wd"] },
  { host: "yandex.com", path: /^\/search\/?$/, keys: ["text"] },
  { host: "yandex.ru", path: /^\/search\/?$/, keys: ["text"] },
  { host: "chatgpt.com", path: /^\/$/, keys: ["q"] },
];

const QUERY_URL = /^https?:\/\/(?:[^@/?#]*@)?([^:/?#]+)(?::\d+)?([^?#]*)\?([^#]*)/i;

type EngineKey = { host: string; path: string; key: string };

const engineKeys = new Map<string, EngineKey | null>();

function decode(text: string): string {
  try {
    return decodeURIComponent(text.replace(/\+/g, " "));
  } catch {
    return text;
  }
}

const bareHost = (host: string) => host.toLowerCase().replace(/^www\./, "");

const barePath = (path: string) => path || "/";

const isHost = (host: string, known: string) => host === known || host.endsWith(`.${known}`);

function engineKey(template: string): EngineKey | null {
  const known = engineKeys.get(template);
  if (known !== undefined) return known;
  const match = QUERY_URL.exec(template);
  const key = match?.[3]!.split("&").find((part) => part.includes("%s"))?.split("=")[0];
  const found = match && key ? { host: bareHost(match[1]!), path: barePath(match[2]!), key: decode(key) } : null;
  if (engineKeys.size < 256) engineKeys.set(template, found);
  return found;
}

function queryKeys(host: string, path: string, engineTemplates: readonly string[]): string[] {
  const keys = KNOWN_ENGINES.filter((engine) => isHost(host, engine.host) && engine.path.test(path)).flatMap((engine) => engine.keys);
  for (const template of engineTemplates) {
    const engine = engineKey(template);
    if (engine && engine.host === host && engine.path === path && !keys.includes(engine.key)) keys.push(engine.key);
  }
  return keys;
}

export function searchTerms(url: string, engineTemplates: readonly string[] = []): string | null {
  const match = QUERY_URL.exec(url);
  if (!match) return null;
  const keys = queryKeys(bareHost(match[1]!), barePath(match[2]!), engineTemplates);
  if (keys.length === 0) return null;
  const items = match[3]!.split("&").map((part) => {
    const at = part.indexOf("=");
    return at < 0 ? [decode(part), null] : [decode(part.slice(0, at)), decode(part.slice(at + 1))];
  });
  for (const key of keys) {
    const value = items.find(([name]) => name === key)?.[1]?.trim();
    if (value) return value;
  }
  return null;
}
