import { CLICKHOUSE_USERS, SECRETS, SERVICES } from "../shared";

export const deploymentGroupId = "dashboard";

export const deploy = ({ secret, service }: any) => ({
  services: {
    [SERVICES.dashboard]: {
      type: "serverless",
      public: true,
      ports: { 3000: { protocol: "http" } },
      dockerfilePath: "Dockerfile",
      minInstances: 1,
      maxInstances: 1,
      env: {
        BETTER_AUTH_URL: "https://ardia.dev",
        AUTH_INTERNAL_URL: `http://${service(SERVICES.server).hostname()}:3000`,
        INTERNAL_AUTH_SECRET: secret(SECRETS.internalAuthSecret),
        MCP_SIGNING_SECRET: secret(SECRETS.dashboardMcpSigningSecret),
        CLICKHOUSE_HOST: service(SERVICES.clickhouse).hostname(),
        CLICKHOUSE_USER: CLICKHOUSE_USERS.reader,
        CLICKHOUSE_PASSWORD: secret(SECRETS.clickhouseReader),
        REPLAYS_HOST: service(SERVICES.objects).hostname(),
        FEEDBACK_OBJECTS_HOST: service(SERVICES.feedbackObjects).hostname(),
        GITHUB_TOKEN: secret(SECRETS.dashboardGithubToken),
        TRIAGE_CLICKHOUSE_USER: CLICKHOUSE_USERS.sandbox,
        TRIAGE_CLICKHOUSE_PASSWORD: secret(SECRETS.clickhouseAdmin),
      },
    },
  },
});
