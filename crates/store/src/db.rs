//! 数据库连接池。
//!
//! 用 sqlx 的运行时查询（query / query_as），不用编译期宏 query!。
//! 原因：编译期宏要求 `DATABASE_URL` 在 cargo build 时就指向一个活库，
//! 那样 CI 和离线环境都编译不过。运行时查询让「编译」和「有数据库」彻底解耦。

use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;

pub type Db = PgPool;

/// 从连接串建池。生产用环境变量，测试里直接传临时库的连接串。
pub async fn connect(url: &str) -> Result<Db, sqlx::Error> {
    PgPoolOptions::new()
        .max_connections(5)
        .acquire_timeout(std::time::Duration::from_secs(5))
        .connect(url)
        .await
}
