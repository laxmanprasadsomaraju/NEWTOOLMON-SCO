FROM node:22-bookworm-slim AS build
WORKDIR /src
COPY apps/web/package.json apps/web/package-lock.json ./
RUN --mount=type=cache,target=/root/.npm npm ci
COPY apps/web .
# Rewrites are fixed at build time, so the engine's in-network address is a build argument.
ARG API_URL=http://api:8080
ENV API_URL=$API_URL NEXT_TELEMETRY_DISABLED=1
RUN npm run build

FROM node:22-bookworm-slim
WORKDIR /app
ENV NODE_ENV=production HOSTNAME=0.0.0.0 PORT=3000 NEXT_TELEMETRY_DISABLED=1 MEDIA_DIR=/data/media
RUN install -d -o node /data/media
COPY --from=build --chown=node /src/.next/standalone ./
COPY --from=build --chown=node /src/.next/static ./.next/static
COPY --from=build --chown=node /src/public ./public
USER node
VOLUME /data
EXPOSE 3000
CMD ["node", "server.js"]
