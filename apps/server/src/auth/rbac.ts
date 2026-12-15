import { createAccessControl } from "better-auth/plugins/access";
import { adminAc, defaultStatements } from "better-auth/plugins/admin/access";

export const RBAC_STATEMENTS = {
  ...defaultStatements,
  dashboard: ["read", "triage"],
  plugin: ["submit", "review", "yank", "delete"],
  officialPlugin: ["publish", "revoke", "manage"],
  signingKey: ["rotate"],
} as const;

export const ac = createAccessControl(RBAC_STATEMENTS);

export const memberRole = ac.newRole({
  plugin: ["submit"],
});

export const adminRole = ac.newRole({
  user: ["list", "get"],
  dashboard: ["read", "triage"],
  plugin: ["submit", "review", "yank", "delete"],
});

export const ownerRole = ac.newRole({
  ...adminAc.statements,
  dashboard: ["read", "triage"],
  plugin: ["submit", "review", "yank", "delete"],
  officialPlugin: ["publish", "revoke", "manage"],
  signingKey: ["rotate"],
});

export type AppRole = "owner" | "admin" | "member";

const ROLE_RANK: Record<AppRole, number> = {
  member: 1,
  admin: 2,
  owner: 3,
};

export function normalizeRole(raw: unknown): AppRole {
  if (raw === "owner" || raw === "admin" || raw === "member") return raw;
  return "member";
}

export function isAppRole(raw: unknown): raw is AppRole {
  return raw === "owner" || raw === "admin" || raw === "member";
}

export function hasMinRole(role: unknown, minRole: AppRole): boolean {
  return ROLE_RANK[normalizeRole(role)] >= ROLE_RANK[minRole];
}

export type AuthUser = {
  id: string;
  email: string;
  name: string;
  role: AppRole;
  emailVerified: boolean;
  isAnonymous: boolean;
  banned: boolean;
  analyticsOptIn: boolean;
  legacyInstallId: string | null;
};

export type ViewerVerdict =
  | { state: "signed-out" }
  | { state: "denied"; email: string | null; role: AppRole; isAnonymous: boolean }
  | { state: "allowed"; id: string; email: string; role: "owner" | "admin" };

export function evaluateAdminAccess(user: AuthUser | null): ViewerVerdict {
  if (!user) return { state: "signed-out" };
  const email = user.email.trim().toLowerCase() || null;
  if (user.banned || user.isAnonymous || !user.emailVerified || !email) {
    return { state: "denied", email, role: user.role, isAnonymous: user.isAnonymous };
  }
  if (user.role !== "owner" && user.role !== "admin") {
    return { state: "denied", email, role: user.role, isAnonymous: false };
  }
  return { state: "allowed", id: user.id, email, role: user.role };
}

export function canSubmitCommunityPlugin(user: AuthUser | null): boolean {
  return Boolean(user && !user.banned && !user.isAnonymous && user.emailVerified && hasMinRole(user.role, "member"));
}

export function canReviewCommunityPlugin(user: AuthUser | null): boolean {
  return Boolean(user && !user.banned && !user.isAnonymous && user.emailVerified && hasMinRole(user.role, "admin"));
}

export function canManageOfficialPlugin(user: AuthUser | null): boolean {
  return Boolean(user && !user.banned && !user.isAnonymous && user.emailVerified && user.role === "owner");
}

export function canKillPlugin(user: AuthUser | null): boolean {
  return Boolean(user && !user.banned && !user.isAnonymous && user.emailVerified && user.role === "owner");
}

export function canManageRoles(user: AuthUser | null): boolean {
  return Boolean(user && !user.banned && !user.isAnonymous && user.emailVerified && user.role === "owner");
}
