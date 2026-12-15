import { POSTGRES_17_7, SECRETS, SERVICES } from "../shared";

export const deploymentGroupId = "server";

export const PUBLIC_URL = "https://ardia.dev";

export const DASHBOARD_PUBLIC_URL = "https://dash.ardia.dev";

export const deploy = ({ secret, service }: any) => ({
  services: {
    [SERVICES.server]: {
      type: "server",
      public: false,
      minInstances: 1,
      memory: "1GB",
      ports: { 3000: { protocol: "http" } },
      dockerfilePath: "Dockerfile",
      env: {
        NODE_ENV: "production",
        PORT: "3000",
        HOST: "0.0.0.0",
        PUBLIC_URL,
        BETTER_AUTH_URL: PUBLIC_URL,
        TRUSTED_ORIGINS: `${PUBLIC_URL},${DASHBOARD_PUBLIC_URL}`,
        DASHBOARD_PUBLIC_URL,
        AUTH_COOKIE_DOMAIN: "ardia.dev",
        PGHOST: service(SERVICES.serverDb).hostname(),
        PGPORT: "5432",
        PGUSER: "ardia",
        PGDATABASE: "ardia",
        PGPASSWORD: secret(SECRETS.serverPostgresPassword),
        BETTER_AUTH_SECRET: secret(SECRETS.betterAuthSecret),
        INTERNAL_AUTH_SECRET: secret(SECRETS.internalAuthSecret),
        OWNER_EMAILS: secret(SECRETS.ownerEmails),
        GOOGLE_CLIENT_ID: secret(SECRETS.googleClientId),
        GOOGLE_CLIENT_SECRET: secret(SECRETS.googleClientSecret),
        GITHUB_CLIENT_ID: secret(SECRETS.githubClientId),
        GITHUB_CLIENT_SECRET: secret(SECRETS.githubClientSecret),
        GITHUB_TOKEN: secret(SECRETS.dashboardGithubToken),
        MARKETPLACE_OFFICIAL_PRIVATE_KEY: secret(SECRETS.marketplaceOfficialPrivateKey),
        MARKETPLACE_OFFICIAL_PUBLIC_KEY: secret(SECRETS.marketplaceOfficialPublicKey),
        MARKETPLACE_COMMUNITY_PRIVATE_KEY: secret(SECRETS.marketplaceCommunityPrivateKey),
        MARKETPLACE_COMMUNITY_PUBLIC_KEY: secret(SECRETS.marketplaceCommunityPublicKey),
        MARKETPLACE_GITHUB_WEBHOOK_SECRET: secret(SECRETS.marketplaceGithubWebhookSecret),
        DISCORD_BOT_TOKEN: secret(SECRETS.discordBotToken),
        CODEX_AUTH_JSON: secret(SECRETS.discordBotCodexAuthJson),
        INFERENCE_MODE: "codex",
        MODEL_ID: "gpt-6-luna",
        OTEL_SERVICE_NAME: "ardia-discord-bot",
        COLLECTOR_HOST: service(SERVICES.collector).hostname(),
        VAULT_CLIENT_IP_HEADER: "fly-client-ip",
        VAULT_REQUIRE_EMAIL_VERIFICATION: "1",
        VAULT_VERIFICATION_WEBHOOK: secret(SECRETS.vaultVerificationWebhook),
        VAULT_VERIFICATION_WEBHOOK_TOKEN: secret(SECRETS.vaultVerificationWebhookToken),
      },
    },

    [SERVICES.serverDb]: {
      type: "server",
      minInstances: 1,
      memory: "1GB",
      ports: { 5432: { protocol: "tcp" } },
      image: POSTGRES_17_7,
      persistentVolumes: { pgdata: { path: "/var/lib/postgresql/data", sizeGb: 20 } },
      env: {
        POSTGRES_USER: "ardia",
        POSTGRES_DB: "ardia",
        POSTGRES_PASSWORD: secret(SECRETS.serverPostgresPassword),
        PGDATA: "/var/lib/postgresql/data/pgdata",
      },
    },
  },
});
