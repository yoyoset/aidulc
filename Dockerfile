# 多阶段构建 aidulc-server (纯 Web 阅读器 + 书库 + 查词 + 同步, 无 CUDA/Python)
FROM rust:bookworm AS builder

RUN apt-get update && apt-get install -y --no-install-recommends \
    pkg-config libssl-dev \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app
COPY src-tauri/Cargo.toml src-tauri/Cargo.lock ./src-tauri/
COPY src-tauri/build.rs ./src-tauri/
COPY src-tauri/assets ./src-tauri/assets
COPY src-tauri/resources ./src-tauri/resources
COPY src-tauri/src ./src-tauri/src
COPY reader ./reader

WORKDIR /app/src-tauri
RUN cargo build --release --no-default-features --features server --bin aidulc-server

FROM debian:bookworm-slim AS runtime

RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates libssl3 curl ffmpeg \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app
COPY --from=builder /app/src-tauri/target/release/aidulc-server /usr/local/bin/aidulc-server
COPY --from=builder /app/reader /app/reader

ENV AIDULC_DATA_DIR=/data \
    AIDULC_READER_DIR=/app/reader \
    AIDULC_PORT=8080 \
    TZ=Asia/Shanghai

EXPOSE 8080
VOLUME ["/data"]

HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
  CMD curl -fsS http://127.0.0.1:8080/api/health || exit 1

CMD ["aidulc-server"]
