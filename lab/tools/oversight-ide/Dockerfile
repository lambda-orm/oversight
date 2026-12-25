# The oversight IDE of this repository, built from its source, with its connection to the lab already made: the IDE keeps
# its connections only in the browser (localStorage), and a script served with the app and run before it writes the one of
# the lab there. The context is the root of the repository.
FROM node:24-alpine AS build
WORKDIR /src
RUN corepack enable
COPY package.json pnpm-lock.yaml pnpm-workspace.yaml ./
COPY packages/ui/package.json packages/ui/
COPY packages/ide/package.json packages/ide/
RUN pnpm install --frozen-lockfile --filter @lambdaorm/oversight-ui... --filter @lambdaorm/oversight-ide...
COPY packages/ui/ packages/ui/
COPY packages/ide/ packages/ide/
RUN pnpm run build
COPY lab/tools/oversight-ide/connection.js packages/ide/dist/lab-connection.js
RUN sed -i 's#<head>#<head><script src="./lab-connection.js"></script>#' packages/ide/dist/index.html && grep -q lab-connection packages/ide/dist/index.html

FROM node:24-alpine
WORKDIR /app
COPY packages/ide/server/server.mjs ./server/server.mjs
COPY --from=build /src/packages/ide/dist/ ./dist/
ENV PORT=8080 NODE_ENV=production
EXPOSE 8080
USER node
HEALTHCHECK --interval=30s --timeout=3s CMD wget -qO- "http://127.0.0.1:${PORT:-8080}/health" >/dev/null || exit 1
CMD ["node", "server/server.mjs"]
