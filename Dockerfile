FROM node:22-slim AS app
WORKDIR /src
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/*
COPY package.json deploy/get-web.mjs ./deploy-in/
RUN mkdir deploy && mv deploy-in/get-web.mjs deploy/ && mv deploy-in/package.json . && node deploy/get-web.mjs

FROM rust:1.94-slim-bookworm AS server
RUN apt-get update && apt-get install -y --no-install-recommends gcc libc6-dev make && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY shared shared
COPY server/Cargo.toml server/Cargo.lock server/
COPY server/migrations server/migrations
COPY server/src server/src
RUN cd server && cargo build --release --locked

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl && rm -rf /var/lib/apt/lists/* && useradd --system --uid 10001 counterpart
COPY --from=server /src/server/target/release/counterpart-server /usr/local/bin/
COPY --from=app /src/app/dist /srv/app
ENV LISTEN=0.0.0.0:4747 WEB_DIR=/srv/app LOG_FORMAT=json
USER counterpart
EXPOSE 4747
HEALTHCHECK --interval=10s --timeout=3s --start-period=20s CMD curl -fsS http://127.0.0.1:4747/health || exit 1
CMD ["counterpart-server"]
