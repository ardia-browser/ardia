import type { GateUser } from "./admin-gate";

export type SessionUser = GateUser & { id?: string };

export async function lookupSessionUser(
  request: Request,
  authBaseUrl: string,
  fetcher: typeof fetch = fetch,
): Promise<SessionUser | null> {
  const headers: Record<string, string> = {};
  const cookie = request.headers.get("cookie");
  if (cookie) headers.cookie = cookie;
  const authorization = request.headers.get("authorization");
  if (authorization) headers.authorization = authorization;
  if (!cookie && !authorization) return null;

  const clientIp = request.headers.get("fly-client-ip") ?? request.headers.get("x-real-ip");
  if (clientIp) headers["x-forwarded-for"] = clientIp;

  const response = await fetcher(`${authBaseUrl}/api/auth/get-session`, {
    method: "GET",
    headers,
  });
  if (response.status === 401) return null;
  if (!response.ok) throw new Error(`Session lookup failed (${response.status})`);
  const payload = (await response.json()) as { user?: SessionUser | null } | null;
  return payload?.user ?? null;
}
