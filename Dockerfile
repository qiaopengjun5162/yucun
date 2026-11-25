# 多阶段构建：编译镜像带完整 Rust 工具链，运行镜像只留一个二进制 + curl。
# sqlx 0.8 用运行时查询，编译期不需要 DATABASE_URL，所以这里不需要连库。
# 版本做成 ARG：CI 用默认值；本地离线可用已缓存镜像覆盖（--build-arg）。

ARG RUST_IMAGE=rust:1.88-slim-bookworm
ARG RUNTIME_IMAGE=debian:bookworm-slim

FROM ${RUST_IMAGE} AS builder

WORKDIR /workspace

# 先只拷清单，构建依赖层；源码没变时这一层命中缓存，重启构建秒级完成。
COPY Cargo.toml Cargo.lock ./
COPY crates/domain/Cargo.toml crates/domain/
COPY crates/store/Cargo.toml crates/store/
COPY crates/app/Cargo.toml crates/app/
COPY crates/api/Cargo.toml crates/api/

RUN mkdir -p src crates/domain/src crates/store/src crates/app/src crates/api/src \
    && echo 'fn main() {}' > src/main.rs \
    && echo '' > src/lib.rs \
    && echo '' > crates/domain/src/lib.rs \
    && echo '' > crates/store/src/lib.rs \
    && echo '' > crates/app/src/lib.rs \
    && echo '' > crates/api/src/lib.rs \
    && cargo build --release --locked \
    && rm -rf src crates/*/src

# 拷真实源码重新构建（touch 让 cargo 重新编译这些 crate）。
COPY src ./src
COPY crates/domain/src crates/domain/src
COPY crates/store/src crates/store/src
COPY crates/app/src crates/app/src
COPY crates/api/src crates/api/src
RUN touch src/main.rs src/lib.rs crates/*/src/lib.rs \
    && cargo build --release --locked --bin yucun

# ── 运行镜像 ─────────────────────────────────────────────────────────────
FROM ${RUNTIME_IMAGE} AS runtime

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --create-home --uid 10001 yucun

WORKDIR /home/yucun

COPY --from=builder /workspace/target/release/yucun /usr/local/bin/yucun

USER yucun

ENV BIND_ADDR=0.0.0.0:3000 \
    RUST_LOG=info

EXPOSE 3000

HEALTHCHECK --interval=15s --timeout=3s --start-period=10s --retries=3 \
    CMD curl -f http://127.0.0.1:3000/healthz || exit 1

ENTRYPOINT ["/usr/local/bin/yucun"]
