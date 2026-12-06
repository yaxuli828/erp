use sqlx::mysql::{MySqlPool, MySqlPoolOptions};
use std::time::Duration;

/// 创建 MySQL 连接池（懒连接：数据库暂不可达时服务也能启动，健康检查会如实报告）
pub fn create_pool(database_url: &str) -> Result<MySqlPool, sqlx::Error> {
    MySqlPoolOptions::new()
        .max_connections(10)
        .min_connections(0)
        .acquire_timeout(Duration::from_secs(5))
        .idle_timeout(Duration::from_secs(600))
        .connect_lazy(database_url)
}