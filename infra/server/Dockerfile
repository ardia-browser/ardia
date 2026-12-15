FROM docker.io/oven/bun:1.4.5-alpine@sha256:da816670775f4c2b4e990b6b1847cf5540dcdc721a42033dd331ce7a88ba6a3b AS server-deps
WORKDIR /app/server
COPY app/package.json app/bun.lock ./
RUN bun install --frozen-lockfile --production

FROM docker.io/library/node:26.12.1-alpine@sha256:40cd011b55415bc894e45b02fdd5a5dfde056921b7d23a64c74f80497af48797 AS bot-deps
WORKDIR /app/bot
RUN npm install -g pnpm@12.21.0
COPY bot/package.json bot/pnpm-lock.yaml bot/pnpm-workspace.yaml ./
RUN pnpm install --frozen-lockfile --prod --ignore-scripts

FROM docker.io/oven/bun:1.4.5-alpine@sha256:da816670775f4c2b4e990b6b1847cf5540dcdc721a42033dd331ce7a88ba6a3b
RUN apk add --no-cache git
WORKDIR /app/server
ENV NODE_ENV=production PORT=3000 HOST=0.0.0.0 DISCORD_BOT_RUNTIME_MODULE=/app/bot/src/runtime.ts
COPY --from=server-deps /app/server/node_modules ./node_modules
COPY app/package.json app/tsconfig.json ./
COPY app/src/ ./src/
COPY app/migrations/ ./migrations/
COPY --from=bot-deps /app/bot/node_modules /app/bot/node_modules
COPY bot/package.json /app/bot/package.json
COPY bot/src/ /app/bot/src/
USER bun
EXPOSE 3000
HEALTHCHECK --interval=30s --timeout=3s --start-period=20s CMD wget -qO- http://127.0.0.1:3000/health || exit 1
CMD ["bun", "run", "src/index.ts"]
