//! 端到端集成测试：连真实 Postgres，跑一件物品的完整生命周期。
//!
//! 设计取舍：
//! - 用 tower::oneshot 直接打 axum 路由，不起真实端口，也不依赖外部 curl。
//! - 数据库连不上时**跳过**（打印提示），保证离线 `cargo test` 全过。
//!   想真正跑它：`DATABASE_URL=postgres://... cargo test --test e2e -- --nocapture`
//! - 每次跑之前 drop/create 一个专用测试库，绝不碰开发库。
//! - 所有断言串在一个测试函数里，避免多个测试并发争抢同一个库。

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;
use yucun::api::router;
use yucun::db;

const E2E_DB: &str = "yucun_e2e";

/// 把一个数据库连接串的最终 db 名换成 target；保留 host/port/user。
fn swap_db(url: &str, target: &str) -> String {
    let no_query = url.split('?').next().unwrap_or(url);
    let prefix = no_query
        .rsplit_once('/')
        .map(|(p, _)| p)
        .unwrap_or(no_query);
    format!("{prefix}/{target}")
}

fn sha(c: char) -> String {
    c.to_string().repeat(64)
}

/// 发一个 HTTP 请求给路由，返回 (状态码, JSON 响应体)。
async fn call(app: &Router, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if body.is_some() {
        builder = builder.header("content-type", "application/json");
    }
    let payload = body.map(|b| b.to_string()).unwrap_or_default();
    let req = builder.body(Body::from(payload)).expect("构造请求失败");
    let resp = app.clone().oneshot(req).await.expect("路由调用失败");
    let status = resp.status();
    let bytes = resp
        .into_body()
        .collect()
        .await
        .expect("读响应体失败")
        .to_bytes();
    let value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).to_string()))
    };
    (status, value)
}

fn id_of(v: &Value) -> String {
    v["id"].as_str().expect("响应里没有 id").to_string()
}

#[tokio::test]
async fn 完整生命周期() {
    let database_url = std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgres://yucun@127.0.0.1:55432/yucun_dev".to_string());

    // 1. 用 admin 连接（postgres 库）重建专用测试库
    let admin = match db::connect(&swap_db(&database_url, "postgres")).await {
        Ok(p) => p,
        Err(e) => {
            eprintln!("⏭  跳过端到端测试：连不上数据库（{e}）。如需真跑，先起 Postgres 并设 DATABASE_URL。");
            return;
        }
    };
    let _ = sqlx::query(&format!("DROP DATABASE IF EXISTS {E2E_DB} WITH (FORCE)"))
        .execute(&admin)
        .await;
    sqlx::query(&format!("CREATE DATABASE {E2E_DB}"))
        .execute(&admin)
        .await
        .expect("建测试库失败");
    admin.close().await;

    // 2. 连测试库，跑 migration
    let pool = db::connect(&swap_db(&database_url, E2E_DB))
        .await
        .expect("连测试库失败");
    sqlx::raw_sql(include_str!("../migrations/0001_init.sql"))
        .execute(&pool)
        .await
        .expect("跑 migration 失败");
    let app = router(pool.clone());

    // 3. 建客户
    let (st, cust) = call(
        &app,
        "POST",
        "/api/customers",
        Some(json!({"name":"张三","phone":"13900000001"})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "建客户：{cust}");
    let cust_id = id_of(&cust);

    // 4. 建两个货位（热仓 / 冷仓）—— 这正是上一版缺失、只能手工 SQL 插的部分
    let (st, hot) = call(
        &app,
        "POST",
        "/api/locations",
        Some(json!({
            "code":"HOT-SH-01","kind":"warehouse","plan":"hot",
            "vendor_name":"上海某仓","humidity_min_pct":40,"humidity_max_pct":65
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "建热仓：{hot}");
    let hot_id = id_of(&hot);

    let (st, cold) = call(
        &app,
        "POST",
        "/api/locations",
        Some(json!({
            "code":"COLD-LYG-A-03","kind":"slot","plan":"cold",
            "vendor_name":"连云港某仓","temp_min_c":15.0,"temp_max_c":25.0
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "建冷仓：{cold}");
    let cold_id = id_of(&cold);

    // 列出货位，确认刚建的两个都在
    let (st, locs) = call(&app, "GET", "/api/locations", None).await;
    assert_eq!(st, StatusCode::OK);
    assert!(locs.as_array().unwrap().len() >= 2, "货位列表应至少 2 条");

    // 5. 建物品（古琴，恒温档）
    let (st, item) = call(
        &app,
        "POST",
        "/api/items",
        Some(json!({
            "customer_id": cust_id,
            "category": "guqin",
            "tier": "climate",
            "title": "蕉叶式古琴，2019",
            "declared_value_cents": 2000000
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "建物品：{item}");
    let item_id = id_of(&item);
    assert_eq!(item["state"], "created");
    let item_uri = format!("/api/items/{item_id}");
    let trans_uri = format!("{item_uri}/transitions");

    // 6. 一串状态变更：揽收 → 入库 → 调拨 → 冷仓 → 申请取回 → 交还
    let steps: Vec<(&str, &str, serde_json::Value, usize)> = vec![
        (
            "created",
            "picked",
            json!({"to_state":"picked","type":"pickup","operator":"乔鹏军",
                   "note":"上门取走，封条 CW-000137 完好",
                   "evidence":[
                     {"type":"photo","sha256":sha('a'),"note":"取走前整体照"},
                     {"type":"signature","sha256":sha('b'),"note":"客户签字"}]}),
            2,
        ),
        (
            "picked",
            "in_hot",
            json!({"to_state":"in_hot","type":"inbound","operator":"仓管张某",
                   "to_location_id":hot_id,
                   "evidence":[{"type":"photo","sha256":sha('c'),"note":"上架照 A03"}]}),
            1,
        ),
        (
            "in_hot",
            "transferring",
            json!({"to_state":"transferring","type":"transfer","operator":"司机李某",
                   "note":"跨城调拨连云港",
                   "evidence":[
                     {"type":"photo","sha256":sha('d'),"note":"出库照"},
                     {"type":"seal","sha256":sha('e'),"note":"封条 CW-000138"}]}),
            2,
        ),
        (
            "transferring",
            "in_cold",
            json!({"to_state":"in_cold","type":"inbound","operator":"仓管王某",
                   "to_location_id":cold_id,
                   "evidence":[{"type":"photo","sha256":sha('f'),"note":"冷仓入库照"}]}),
            1,
        ),
        (
            "in_cold",
            "returning",
            json!({"to_state":"returning","type":"return_request","operator":"客服小赵",
                   "note":"客户申请取回",
                   "evidence":[
                     {"type":"signature","sha256":sha('1'),"note":"取回申请签字"},
                     {"type":"photo","sha256":sha('2'),"note":"出库照"}]}),
            2,
        ),
        (
            "returning",
            "returned",
            json!({"to_state":"returned","type":"hand_over","operator":"乔鹏军",
                   "note":"当面验收，封条完好",
                   "evidence":[
                     {"type":"photo","sha256":sha('3'),"note":"验收照"},
                     {"type":"signature","sha256":sha('4'),"note":"双方签字"}]}),
            2,
        ),
    ];

    for (from, to, mut body, expect_ev) in steps {
        // 每步都带乐观锁，验证并发保护在真实路径上也生效
        body["expected_from_state"] = json!(from);
        let (st, out) = call(&app, "POST", &trans_uri, Some(body)).await;
        assert_eq!(st, StatusCode::CREATED, "{from}→{to} 失败：{out}");
        assert_eq!(out["from_state"], from);
        assert_eq!(out["to_state"], to);
        assert_eq!(out["evidence_count"], expect_ev);
    }

    // 7. 终态：物品应显示"已交还"，位置回到空（交还时没传 to_location）
    let (st, final_item) = call(&app, "GET", &item_uri, None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(final_item["state"], "returned");
    assert_eq!(final_item["state_label"], "已交还");

    // 8. 哈希链：6 条全部 ok
    let (st, chain) = call(&app, "GET", &format!("{item_uri}/chain"), None).await;
    assert_eq!(st, StatusCode::OK);
    let chain = chain.as_array().expect("链应是数组");
    assert_eq!(chain.len(), 6, "应有 6 条流转");
    assert!(
        chain.iter().all(|r| r["ok"] == true),
        "哈希链应全部 ok：{:?}",
        chain
    );

    // 9. 时间线：6 条，每条都带证据，最后一条是交还
    let (st, timeline) = call(&app, "GET", &format!("{item_uri}/timeline"), None).await;
    assert_eq!(st, StatusCode::OK);
    let timeline = timeline.as_array().expect("时间线应是数组");
    assert_eq!(timeline.len(), 6);
    assert!(
        !timeline[0]["evidence"].as_array().unwrap().is_empty(),
        "首条应有证据"
    );
    assert_eq!(timeline[5]["to_state"], "returned");
    assert_eq!(timeline[5]["operator"], "乔鹏军");

    // 10. 列表筛选：按客户 / 按状态
    let (st, by_cust) = call(
        &app,
        "GET",
        &format!("/api/items?customer_id={cust_id}"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(by_cust.as_array().unwrap().len(), 1);

    let (st, by_state) = call(&app, "GET", "/api/items?state=returned", None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(by_state.as_array().unwrap().len(), 1);

    // 11. 拒绝路径：终态不能再流转
    let (st, rejected) = call(
        &app,
        "POST",
        &trans_uri,
        Some(json!({
            "to_state":"in_hot","type":"transfer","operator":"某人",
            "evidence":[{"type":"photo","sha256":sha('9')}]
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT, "终态应拒绝流转：{rejected}");
    println!("✓ 端到端生命周期通过：建客户→建货位→建物品→6 次流转→验链→时间线→筛选→终态拒绝");

    pool.close().await;
}
