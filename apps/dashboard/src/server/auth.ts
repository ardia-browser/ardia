import { getRequest } from "@tanstack/react-start/server";
import { viewerFor, type GateUser, type Viewer } from "./admin-gate";
import { devAuthBypass, serverEnv } from "./env";
import { lookupSessionUser, type SessionUser } from "./session-lookup";

export const DEV_BYPASS_USER_ID = "dev-bypass";

function authBaseUrl(): string {
  const raw =
    serverEnv("AUTH_INTERNAL_URL") ??
    serverEnv("BETTER_AUTH_URL") ??
    "http://127.0.0.1:3000";
  return raw.replace(/\/+$/, "");
}

function internalAuthSecret(): string {
  return serverEnv("INTERNAL_AUTH_SECRET") ?? "";
}

export function fetchSessionUser(request: Request): Promise<SessionUser | null> {
  return lookupSessionUser(request, authBaseUrl());
}

export async function currentViewer(): Promise<Viewer> {
  if (devAuthBypass()) return { state: "allowed", email: "dev-bypass@localhost", role: "owner" };
  return viewerFor(await fetchSessionUser(getRequest()));
}

export async function currentUserId(): Promise<string | null> {
  if (devAuthBypass()) return DEV_BYPASS_USER_ID;
  const user = await fetchSessionUser(getRequest());
  return typeof user?.id === "string" ? user.id : null;
}

export async function viewerById(id: string): Promise<Viewer> {
  if (devAuthBypass()) {
    return id === DEV_BYPASS_USER_ID
      ? { state: "allowed", email: "dev-bypass@localhost", role: "owner" }
      : { state: "signed-out" };
  }
  const secret = internalAuthSecret();
  if (!secret) throw new Error("INTERNAL_AUTH_SECRET is not set");
  const response = await fetch(`${authBaseUrl()}/api/internal/auth/user/${encodeURIComponent(id)}`, {
    method: "GET",
    headers: { "x-ardia-internal-secret": secret },
  });
  if (response.status === 404) return { state: "signed-out" };
  if (!response.ok) throw new Error(`Auth lookup failed (${response.status})`);
  const payload = (await response.json()) as { user?: GateUser | null } | null;
  return viewerFor(payload?.user ?? null);
}
