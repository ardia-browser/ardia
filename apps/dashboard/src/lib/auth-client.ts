export type SocialProvider = "google" | "github";

function authOrigin(): string {
  const configured = import.meta.env.VITE_AUTH_URL as string | undefined;
  return configured ? configured.replace(/\/+$/, "") : "";
}

export async function signInWithSocial(provider: SocialProvider, callbackURL: string, errorCallbackURL: string): Promise<void> {
  const response = await fetch(`${authOrigin()}/api/auth/sign-in/social`, {
    method: "POST",
    credentials: "include",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ provider, callbackURL, errorCallbackURL }),
  });
  if (!response.ok) {
    throw new Error(`Could not start ${provider} sign-in`);
  }
  const data = (await response.json()) as { url?: string };
  if (!data?.url) {
    throw new Error(`Could not start ${provider} sign-in`);
  }
  window.location.assign(data.url);
}

export async function signOut(redirectUrl = "/sign-in"): Promise<void> {
  const response = await fetch(`${authOrigin()}/api/auth/sign-out`, {
    method: "POST",
    credentials: "include",
    headers: { "content-type": "application/json" },
    body: "{}",
  });
  if (!response.ok) {
    throw new Error(`Sign-out failed (${response.status})`);
  }
  window.location.replace(redirectUrl);
}
