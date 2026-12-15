export type AdminRole = "owner" | "admin";

export type Viewer =
  | { state: "signed-out" }
  | { state: "denied"; email: string | null }
  | { state: "allowed"; email: string; role?: AdminRole };

export type GateUser = {
  email?: string | null;
  emailVerified?: boolean | null;
  role?: unknown;
  isAnonymous?: boolean | null;
  banned?: boolean | null;
};

export function isAdminRole(role: unknown): role is AdminRole {
  return role === "owner" || role === "admin";
}

export function viewerFor(user: GateUser | null): Viewer {
  if (!user) return { state: "signed-out" };
  const email = user.email?.trim().toLowerCase() || null;
  if (
    !email ||
    user.emailVerified !== true ||
    user.isAnonymous === true ||
    user.banned === true ||
    !isAdminRole(user.role)
  ) {
    return { state: "denied", email };
  }
  return { state: "allowed", email, role: user.role };
}
