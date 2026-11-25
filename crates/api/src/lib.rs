//! 隅存 · 接口层
//!
//! 最薄的一层：JSON → 用例 → JSON。所有实质判断都在 app / domain。
//! 本层只做三件事：请求反序列化、把 StoreError 映射成 HTTP 状态码、响应序列化。

mod dto;

use axum::extract::{Path, Query, Request, State};
use axum::http::{header, HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::json;
use uuid::Uuid;
use yucun_store::error::{ErrorKind, StoreError};
use yucun_store::Db;

pub use dto::*;

// ── HTTP 错误映射：本层的职责 ────────────────────────────────────────────

struct ApiError(StoreError);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (kind, message) = self.0.classify();
        let status = match kind {
            ErrorKind::Conflict => StatusCode::CONFLICT,
            ErrorKind::BadRequest => StatusCode::BAD_REQUEST,
            ErrorKind::Unprocessable => StatusCode::UNPROCESSABLE_ENTITY,
            ErrorKind::Server => StatusCode::INTERNAL_SERVER_ERROR,
        };
        (status, Json(json!({ "error": message }))).into_response()
    }
}

type ApiResult<T> = Result<T, ApiError>;

impl From<StoreError> for ApiError {
    fn from(e: StoreError) -> Self {
        ApiError(e)
    }
}

// ── 路由 ─────────────────────────────────────────────────────────────────

pub fn router(db: Db) -> Router {
    Router::new()
        .route("/healthz", get(healthz))
        .route("/api/customers", post(create_customer))
        .route("/api/locations", post(create_location).get(list_locations))
        .route("/api/items", post(create_item).get(list_items))
        .route("/api/items/{id}", get(get_item))
        .route("/api/items/{id}/transitions", post(create_transition))
        .route("/api/items/{id}/chain", get(verify_chain))
        .route("/api/items/{id}/timeline", get(get_timeline))
        // 只读接口允许浏览器跨域读取：客户把 verify.html 放任意地方都能自验。
        // 只对 GET / OPTIONS 放行，写接口仍需同源，不给跨站写入留口子。
        .layer(axum::middleware::from_fn(cors_reads_only))
        .with_state(db)
}

/// 给读取请求加 CORS 头；写请求（POST 等）不加，浏览器跨站写会被拦住。
async fn cors_reads_only(request: Request, next: Next) -> Response {
    let method = request.method().clone();
    let mut response = next.run(request).await;
    if method == Method::GET || method == Method::OPTIONS {
        response.headers_mut().insert(
            header::ACCESS_CONTROL_ALLOW_ORIGIN,
            HeaderValue::from_static("*"),
        );
        response.headers_mut().insert(
            header::ACCESS_CONTROL_ALLOW_METHODS,
            HeaderValue::from_static("GET, OPTIONS"),
        );
    }
    response
}

async fn healthz(State(db): State<Db>) -> Response {
    let db_ok = sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(&db)
        .await
        .is_ok();
    // DB 不通就报 503：容器 healthcheck / 负载均衡据此把实例判为不健康。
    // 与 main.rs 里「压根连不上库」的降级分支保持同一语义。
    let status = if db_ok {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (
        status,
        Json(HealthOut {
            status: if db_ok { "ok" } else { "degraded" },
            db: db_ok,
        }),
    )
        .into_response()
}

async fn create_customer(
    State(db): State<Db>,
    Json(input): Json<CreateCustomer>,
) -> ApiResult<(StatusCode, Json<CustomerOut>)> {
    let row = yucun_app::register_customer(&db, input.into()).await?;
    Ok((StatusCode::CREATED, Json(row.into())))
}

async fn create_location(
    State(db): State<Db>,
    Json(input): Json<CreateLocation>,
) -> ApiResult<(StatusCode, Json<LocationOut>)> {
    let row = yucun_app::open_location(&db, input.into()).await?;
    Ok((StatusCode::CREATED, Json(row)))
}

async fn list_locations(State(db): State<Db>) -> ApiResult<Json<Vec<LocationOut>>> {
    Ok(Json(yucun_app::all_locations(&db).await?))
}

async fn create_item(
    State(db): State<Db>,
    Json(input): Json<CreateItem>,
) -> ApiResult<(StatusCode, Json<ItemOut>)> {
    let row = yucun_app::open_item(&db, input.into()).await?;
    Ok((StatusCode::CREATED, Json(row.into())))
}

async fn get_item(State(db): State<Db>, Path(id): Path<Uuid>) -> ApiResult<Json<ItemOut>> {
    let row = yucun_app::find_item(&db, id).await?;
    Ok(Json(row.into()))
}

async fn list_items(
    State(db): State<Db>,
    Query(q): Query<ItemListQuery>,
) -> ApiResult<Json<Vec<ItemOut>>> {
    let rows = yucun_app::search_items(&db, q.customer_id, q.state).await?;
    Ok(Json(rows.into_iter().map(ItemOut::from).collect()))
}

async fn create_transition(
    State(db): State<Db>,
    Path(id): Path<Uuid>,
    Json(input): Json<CreateTransition>,
) -> ApiResult<(StatusCode, Json<TransitionOut>)> {
    let row = yucun_app::move_item(&db, id, input.into()).await?;
    Ok((StatusCode::CREATED, Json(row.into())))
}

async fn verify_chain(
    State(db): State<Db>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<ChainRow>>> {
    Ok(Json(yucun_app::chain_of(&db, id).await?))
}

async fn get_timeline(
    State(db): State<Db>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<TimelineRow>>> {
    Ok(Json(yucun_app::timeline_of(&db, id).await?))
}
