//! 统一错误类型。
//!
//! 关键：数据库触发器抛的业务规则错误（SQLSTATE P0001）要映射成 409 Conflict，
//! 并把 PostgreSQL 的原文返回给调用方——「非法状态转移：created → returned」
//! 这种提示比一个笼统的 500 有用得多。

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("数据库错误: {0}")]
    Db(#[from] sqlx::Error),

    #[error("参数错误: {0}")]
    BadRequest(String),

    #[error("未找到: {0}")]
    NotFound(String),

    #[error("业务规则拒绝: {0}")]
    Conflict(String),
}

pub type ApiResult<T> = Result<T, AppError>;

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, message) = match self {
            AppError::Db(ref e) => classify_db_error(e),
            AppError::BadRequest(m) => (StatusCode::BAD_REQUEST, m),
            AppError::NotFound(m) => (StatusCode::NOT_FOUND, m),
            AppError::Conflict(m) => (StatusCode::CONFLICT, m),
        };
        (status, Json(json!({ "error": message }))).into_response()
    }
}

/// 把 sqlx 错误翻译成 HTTP 状态码 + 人能看懂的消息。
fn classify_db_error(e: &sqlx::Error) -> (StatusCode, String) {
    if let sqlx::Error::Database(db) = e {
        let message = db.message().to_string();
        return match db.code().as_deref() {
            // RAISE EXCEPTION 默认就是 P0001：我们所有业务规则拒绝都走这里
            Some("P0001") => (StatusCode::CONFLICT, message),
            // 唯一约束：手机号重复、枚举重复等
            Some("23505") => (StatusCode::CONFLICT, format!("记录已存在：{message}")),
            // 外键不存在：客户 ID、货位 ID 写错
            Some("23503") => (
                StatusCode::UNPROCESSABLE_ENTITY,
                format!("关联的记录不存在：{message}"),
            ),
            // check 约束：金额越界、sha256 格式不对
            Some("23514") => (StatusCode::BAD_REQUEST, format!("数据不合规：{message}")),
            // 非空约束：必填字段漏了
            Some("23502") => (StatusCode::BAD_REQUEST, format!("缺少必填字段：{message}")),
            _ => (StatusCode::INTERNAL_SERVER_ERROR, message),
        };
    }
    (StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 业务错误映射成冲突() {
        let err = AppError::Conflict("非法状态转移".into());
        let resp = err.into_response();
        assert_eq!(resp.status(), StatusCode::CONFLICT);
    }

    #[test]
    fn 参数错误映射成_400() {
        let resp = AppError::BadRequest("手机号不能为空".into()).into_response();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    #[test]
    fn 未找到映射成_404() {
        let resp = AppError::NotFound("物品不存在".into()).into_response();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    }
}
