import { useState } from "react";
import CloudBackground from "@/components/ruixen/cloud-background";
import { FormButton, FormGroup, GlassForm } from "@/components/ruixen/glass-form";
import ScrambleText from "@/components/ruixen/scramble-text";
import { signInWithSocial, type SocialProvider } from "@/lib/auth-client";
import { safeNext } from "@/lib/safe-next";

export function SignInScreen({ next }: { next: string }) {
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  async function submitSocial(provider: SocialProvider) {
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      const origin = window.location.origin;
      await signInWithSocial(provider, `${origin}${safeNext(next)}`, `${origin}/sign-in`);
    } catch {
      setError(`Couldn't start ${provider === "google" ? "Google" : "GitHub"} sign-in. Try again.`);
      setBusy(false);
    }
  }

  return (
    <main className="relative grid min-h-dvh place-items-center overflow-hidden px-5 py-12">
      <CloudBackground />
      <div className="relative flex w-full max-w-[380px] flex-col items-center gap-8">
        <div className="flex flex-col items-center gap-3 text-center">
          <img src="/app-icon.png" alt="" width={56} height={56} className="size-14 rounded-[15px] shadow-[0_8px_24px_rgba(0,0,0,0.18)]" />
          <ScrambleText as="h1" playOnMount className="text-[1.65rem] font-semibold tracking-[-0.025em]">
            Ardia dashboard
          </ScrambleText>
          <p className="max-w-72 text-sm text-foreground/60">Private. Sign in with the Google or GitHub account of an owner or admin.</p>
        </div>
        <GlassForm onSubmit={() => void submitSocial("google")}>
          <FormGroup
            footer={
              error ? (
                <span role="alert" className="text-bad">
                  {error}
                </span>
              ) : undefined
            }
          >
            <FormButton disabled={busy} busy={busy}>
              {busy ? "Signing in…" : "Continue with Google"}
            </FormButton>
          </FormGroup>
          <button
            type="button"
            disabled={busy}
            onClick={() => void submitSocial("github")}
            className="rounded-[12px] border border-border/70 bg-background/60 px-3 py-2 text-xs font-medium text-foreground transition hover:bg-background disabled:opacity-50"
          >
            Continue with GitHub
          </button>
        </GlassForm>
      </div>
    </main>
  );
}
