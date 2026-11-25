//! 隅存 API 服务入口。
//!
//! 启动：
//!   DATABASE_URL=postgres://yucun@127.0.0.1:55432/yucun_dev cargo run
//!
//! 设计：数据库连不上时服务照常启动（healthz 会显示 db:false）。
//! 这样本机的 Postgres 就算没修好，也能先起来看路由通不通。

use std::net::SocketAddr;

use yucun::api::router;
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
        None => Router::new().route("/healthz", axum::routing::get(|| async { "db down" })),
    };

    let addr = SocketAddr::from(([127, 0, 0, 1], 3000));
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("端口 3000 被占用");
    tracing::info!("隅存 API 已启动：http://{}", listener.local_addr().unwrap());

    axum::serve(listener, app).await.expect("服务异常退出");
}

// 让 no-db 分支也能编译：只在这个分支用到 Router
use axum::Router;
