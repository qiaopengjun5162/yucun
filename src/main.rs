//! 隅存 API 服务入口。
//!
//! 启动：
//!   DATABASE_URL=postgres://yucun@127.0.0.1:55432/yucun_dev cargo run
//!
//! 环境变量：
//!   DATABASE_URL  数据库连接串（必填，缺省值仅用于本机裸跑）
//!   BIND_ADDR     监听地址，默认 0.0.0.0:3000（容器必须绑 0.0.0.0 才能被外部访问）
//!   RUST_LOG      日志级别，默认 info
//!
//! 设计：数据库连不上时服务照常启动，但 /healthz 返回 503（不是 200），
//! 让容器编排/监控能正确判定"不健康"。本机 Postgres 没修好时也能起来看路由通不通。

use std::net::SocketAddr;

use axum::{routing::get, Json, Router};
use yucun::api::{router, HealthOut};
use yucun::db;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    let database_url = std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgres://yucun@127.0.0.1:55432/yucun_dev".to_string());

    let pool = match db::connect(&database_url).await {
        Ok(p) => {
            tracing::info!("数据库已连接");
            Some(p)
        }
        Err(e) => {
            tracing::warn!(
                "数据库连不上（{}）——服务仍启动，/healthz 会显示 db:false",
                e
            );
            None
        }
    };

    let app = match pool {
        Some(p) => router(p),
        // DB 挂了要如实回报不健康：返回 503 + JSON，而不是 200 纯文本。
        // 否则容器 healthcheck / 负载均衡会把一个用不了的实例当成活的。
        None => Router::new().route(
            "/healthz",
            get(|| async {
                (
                    axum::http::StatusCode::SERVICE_UNAVAILABLE,
                    Json(HealthOut {
                        status: "degraded",
                        db: false,
                    }),
                )
            }),
        ),
    };

    let bind_addr = std::env::var("BIND_ADDR").unwrap_or_else(|_| "0.0.0.0:3000".to_string());
    let addr: SocketAddr = bind_addr.parse().expect("BIND_ADDR 不是合法的 host:port");
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .unwrap_or_else(|e| panic!("监听 {addr} 失败：{e}"));
    tracing::info!("隅存 API 已启动：http://{}", listener.local_addr().unwrap());

    axum::serve(listener, app).await.expect("服务异常退出");
}
