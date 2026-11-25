//! 存储层错误类型——纯 Rust，不认识 HTTP。
//!
//! 分层要点：基础设施层只描述「发生了什么」，不决定「返回什么状态码」。
//! 把 SQLSTATE 翻译成 409 / 400 是接口层（api crate）的职责。

use thiserror::Error;

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("数据库错误: {0}")]
    Db(#[from] sqlx::Error),

    #[error("参数错误: {0}")]
    BadRequest(String),

    #[error("未找到: {0}")]
    NotFound(String),

    #[error("业务规则拒绝: {0}")]
    Conflict(String),
}

pub type StoreResult<T> = Result<T, StoreError>;

/// 给接口层用的分类 + 干净的消息。接口层据此决定 HTTP 状态码。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    Conflict,
    BadRequest,
    Unprocessable,
    Server,
}

impl StoreError {
    pub fn classify(&self) -> (ErrorKind, String) {
        match self {
            StoreError::BadRequest(m) => (ErrorKind::BadRequest, m.clone()),
            StoreError::NotFound(m) => (ErrorKind::BadRequest, m.clone()),
            StoreError::Conflict(m) => (ErrorKind::Conflict, m.clone()),
            StoreError::Db(e) => classify_db(e),
        }
    }
}

fn classify_db(e: &sqlx::Error) -> (ErrorKind, String) {
    if let sqlx::Error::Database(db) = e {
        let message = db.message().to_string();
        return match db.code().as_deref() {
            Some("P0001") => (ErrorKind::Conflict, message),
            Some("23505") => (ErrorKind::Conflict, format!("记录已存在：{message}")),
            Some("23503") => (
                ErrorKind::Unprocessable,
                format!("关联的记录不存在：{message}"),
            ),
            Some("23514") => (ErrorKind::BadRequest, format!("数据不合规：{message}")),
            Some("23502") => (ErrorKind::BadRequest, format!("缺少必填字段：{message}")),
            _ => (ErrorKind::Server, message),
        };
    }
    (ErrorKind::Server, e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 业务冲突分类正确() {
        let e = StoreError::Conflict("非法状态转移".into());
        assert_eq!(e.classify().0, ErrorKind::Conflict);
    }

    #[test]
    fn 参数错误分类正确() {
        let e = StoreError::BadRequest("手机号不能为空".into());
        assert_eq!(e.classify().0, ErrorKind::BadRequest);
    }
}
