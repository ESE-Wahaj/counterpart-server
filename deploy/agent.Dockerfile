# The computer the server agent works on: Node, Git and the AI agents.
# Your project needs Python, Java or something else to run its tests? Add it here.
FROM node:22-slim
RUN apt-get update && apt-get install -y --no-install-recommends git ca-certificates curl python3 make g++ tini bubblewrap && rm -rf /var/lib/apt/lists/*
RUN npm install -g --no-audit --no-fund @anthropic-ai/claude-code @openai/codex @google/gemini-cli opencode-ai
WORKDIR /opt/counterpart
COPY package.json package-lock.json ./
RUN npm ci --omit=dev --no-audit --no-fund
COPY src src
COPY shared shared
RUN mkdir /data && chown node:node /data
ENV COUNTERPART_HOME=/data HOME=/data/home
USER node
# tini passes on the stop signal, and clears away programs that builds leave behind.
ENTRYPOINT ["tini", "--"]
CMD ["sh", "-c", "mkdir -p /data/home && exec node --disable-warning=ExperimentalWarning src/cli.ts runner"]
