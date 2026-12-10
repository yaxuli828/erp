use erp_backend::{db, routes, AppState};
use tower_http::cors::{AllowOrigin, Any, CorsLayer};
use tower_http::trace::TraceLayer;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    dotenvy::dotenv().ok();

    // 生产环境守卫：ERP_ENV 大小写不敏感、兼容 production/prod；
    // 必须配置非默认 JWT_SECRET 与 CORS_ORIGIN，否则拒绝启动（避免裸奔上线）
    let is_production = std::env::var("ERP_ENV")
        .map(|v| v.eq_ignore_ascii_case("production") || v.eq_ignore_ascii_case("prod"))
        .unwrap_or(false);
    if is_production {
        let secret = std::env::var("JWT_SECRET").unwrap_or_default();
        if secret.is_empty() || secret == "dev-secret-change-me" {
            eprintln!("致命错误：ERP_ENV=production 时必须设置非默认的 JWT_SECRET");
            std::process::exit(1);
        }
        // 生产环境未配置 CORS_ORIGIN 会退回 Any（允许任意源），视为配置错误拒启。
        // 配置方法：设置 CORS_ORIGIN=https://your-domain（多个用逗号分隔）
        if std::env::var("CORS_ORIGIN").map(|v| v.trim().is_empty()).unwrap_or(true) {
            eprintln!("致命错误：ERP_ENV=production 时必须配置 CORS_ORIGIN（如 CORS_ORIGIN=https://your-domain，多个用逗号分隔）");
            std::process::exit(1);
        }
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("info,tower_http=debug")),
        )
        .init();

    let database_url = std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "mysql://root:root@localhost:3306/erp".to_string());

    let db = db::create_pool(&database_url)?;

    // 数据库不可达时不阻塞启动：健康检查接口会如实反映状态
    if let Err(e) = sqlx::query("SELECT 1").execute(&db).await {
        tracing::warn!("MySQL 暂时不可达，服务仍会启动（/api/health 会报告数据库状态）: {e}");
    }

    // CORS：CORS_ORIGIN 配置允许的 Origin（逗号分隔）；未配置时保持开发默认 Any
    let cors = match std::env::var("CORS_ORIGIN") {
        Ok(origins) if !origins.trim().is_empty() => {
            let list: Vec<_> = origins
                .split(',')
                .filter_map(|s| s.trim().parse().ok())
                .collect();
            // 配置了但全部条目解析失败：AllowOrigin::list(空) 会拒绝一切跨域且无告警，
            // 前端整体不可用极难排查——视为配置错误，启动即退出
            if list.is_empty() {
                eprintln!("致命错误：CORS_ORIGIN 已配置但无任何合法 Origin（条目格式须为 http(s)://host[:port]）: {origins:?}");
                std::process::exit(1);
            }
            CorsLayer::new()
                .allow_origin(AllowOrigin::list(list))
                .allow_methods(Any)
                .allow_headers(Any)
        }
        _ => CorsLayer::new()
            .allow_origin(Any)
            .allow_methods(Any)
            .allow_headers(Any),
    };

    let state = AppState { db: db.clone() };
    let app = routes::router(state)
        .layer(TraceLayer::new_for_http())
        .layer(cors);

    let addr = std::env::var("BIND_ADDR").unwrap_or_else(|_| "0.0.0.0:8080".to_string());
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    tracing::info!("ERP 后端服务启动: http://{addr}");
    axum::serve(listener, app).await?;
    Ok(())
}

