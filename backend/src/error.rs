use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;

/// 统一的应用错误类型，自动转换为 JSON 错误响应
#[derive(Debug)]
pub enum AppError {
    Database(sqlx::Error),
    NotFound(String),
    BadRequest(String),
    /// 请求参数类型/格式错误（对齐 serde 反序列化失败的 axum 口径：Json/Query 拒绝亦为 422）
    UnprocessableEntity(String),
    Unauthorized(String),
    Forbidden(String),
    /// 并发冲突（死锁/锁等待超时）：InnoDB 已自动回滚受害事务，数据无损，提示重试
    Conflict(String),
    /// 登录尝试次数过多（限速）
    TooManyRequests(String),
    #[allow(dead_code)]
    Internal(String),
}

impl From<sqlx::Error> for AppError {
    fn from(e: sqlx::Error) -> Self {
        // 死锁（1213）/锁等待超时（1205）：InnoDB 已回滚受害事务，数据无损，
        // 统一映射 409 可重试提示，避免主写路径裸 500（与 import 路径口径一致）
        if crate::routes::is_deadlock(&e) {
            return AppError::Conflict("操作冲突，请重试".into());
        }
        AppError::Database(e)
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, message) = match self {
            AppError::Database(e) => {
                tracing::error!("数据库错误: {e}");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "数据库操作失败".to_string(),
                )
            }
            AppError::NotFound(msg) => (StatusCode::NOT_FOUND, msg),
            AppError::BadRequest(msg) => (StatusCode::BAD_REQUEST, msg),
            AppError::UnprocessableEntity(msg) => (StatusCode::UNPROCESSABLE_ENTITY, msg),
            AppError::Unauthorized(msg) => (StatusCode::UNAUTHORIZED, msg),
            AppError::Forbidden(msg) => (StatusCode::FORBIDDEN, msg),
            AppError::Conflict(msg) => (StatusCode::CONFLICT, msg),
            AppError::TooManyRequests(msg) => (StatusCode::TOO_MANY_REQUESTS, msg),
            AppError::Internal(msg) => {
                tracing::error!("内部错误: {msg}");
                (StatusCode::INTERNAL_SERVER_ERROR, "服务器内部错误".to_string())
            }
        };
        (status, Json(json!({ "error": message }))).into_response()
    }
}

pub type AppResult<T> = Result<T, AppError>;