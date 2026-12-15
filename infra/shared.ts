export const SERVICES = {
  clickhouse: "ph-clickhouse",
  objects: "ph-objects",
  collector: "otel-collector",
  feedback: "ardia-feedback",
  feedbackObjects: "ardia-feedback-objects",
  docs: "ardia-docs",
  dashboard: "dashboard",
  server: "ardia-server",
  serverDb: "ardia-server-db",
} as const;

export const POSTGRES_17_7 = "docker.io/library/postgres@sha256:bb377b7239d2774ac8cc76f481596ce96c5a6b5e9d141f6d0a0ee371a6e7c0f2";

export const SEAWEEDFS_4_51 = "docker.io/chrislusf/seaweedfs@sha256:f7a49e3f3972ebed5be2ed4befa4a0c68eb7bdddba6e692d42729ceb545134b8";

export const SECRETS = {
  clickhouseAdmin: "TELEMETRY_CLICKHOUSE_ADMIN_PASSWORD",
  clickhouseOtel: "TELEMETRY_CLICKHOUSE_OTEL_PASSWORD",
  clickhouseReader: "TELEMETRY_CLICKHOUSE_READER_PASSWORD",
  replaysReadToken: "TELEMETRY_REPLAYS_READ_TOKEN",
  dashboardGithubToken: "DASHBOARD_GITHUB_TOKEN",
  feedbackUploadSecret: "FEEDBACK_UPLOAD_SECRET",
  feedbackGithubIssuesToken: "FEEDBACK_GITHUB_ISSUES_TOKEN",
  donateStripeKey: "DONATE_STRIPE_KEY",
  discordBotToken: "DISCORD_BOT_TOKEN",
  discordBotCodexAuthJson: "DISCORD_BOT_CODEX_AUTH_JSON",
  betterAuthSecret: "BETTER_AUTH_SECRET",
  internalAuthSecret: "INTERNAL_AUTH_SECRET",
  dashboardMcpSigningSecret: "DASHBOARD_MCP_SIGNING_SECRET",
  serverPostgresPassword: "SERVER_POSTGRES_PASSWORD",
  ownerEmails: "OWNER_EMAILS",
  googleClientId: "GOOGLE_CLIENT_ID",
  googleClientSecret: "GOOGLE_CLIENT_SECRET",
  githubClientId: "GITHUB_CLIENT_ID",
  githubClientSecret: "GITHUB_CLIENT_SECRET",
  marketplaceOfficialPrivateKey: "MARKETPLACE_OFFICIAL_PRIVATE_KEY",
  marketplaceOfficialPublicKey: "MARKETPLACE_OFFICIAL_PUBLIC_KEY",
  marketplaceCommunityPrivateKey: "MARKETPLACE_COMMUNITY_PRIVATE_KEY",
  marketplaceCommunityPublicKey: "MARKETPLACE_COMMUNITY_PUBLIC_KEY",
  marketplaceGithubWebhookSecret: "MARKETPLACE_GITHUB_WEBHOOK_SECRET",
  vaultVerificationWebhook: "VAULT_VERIFICATION_WEBHOOK",
  vaultVerificationWebhookToken: "VAULT_VERIFICATION_WEBHOOK_TOKEN",
} as const;

export const CLICKHOUSE_USERS = { reader: "reader", sandbox: "sandbox" } as const;
