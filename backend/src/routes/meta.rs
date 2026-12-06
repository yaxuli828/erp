// 单位维护 / 分类维护：结构相同的两张表，用宏生成两个独立路由模块

macro_rules! meta_module {
    ($mod_name:ident, $table:literal, $label:literal) => {
        pub mod $mod_name {
            use axum::extract::{Path, State};
            use axum::routing::get;
            use axum::{Json, Router};
            use serde::{Deserialize, Serialize};

            use crate::auth::AuthUser;
            use crate::error::{AppError, AppResult};
            use crate::AppState;

            #[derive(Debug, sqlx::FromRow, Serialize)]
            pub struct Item {
                pub id: i64,
                pub name: String,
                pub remark: String,
            }

            #[derive(Debug, Deserialize)]
            pub struct Input {
                pub name: String,
                #[serde(default)]
                pub remark: Option<String>,
            }

            pub fn routes() -> Router<AppState> {
                Router::new()
                    .route("/", get(list).post(create))
                    .route("/{id}", axum::routing::put(update).delete(remove))
            }

            async fn list(
                _auth: AuthUser,
                State(state): State<AppState>,
            ) -> AppResult<Json<Vec<Item>>> {
                let rows = sqlx::query_as::<_, Item>(concat!(
                    "SELECT id, name, remark FROM ",
                    $table,
                    " ORDER BY id"
                ))
                .fetch_all(&state.db)
                .await?;
                Ok(Json(rows))
            }

            async fn create(
                _auth: AuthUser,
                State(state): State<AppState>,
                Json(p): Json<Input>,
            ) -> AppResult<Json<Item>> {
                let name = p.name.trim().to_string();
                if name.is_empty() {
                    return Err(AppError::BadRequest("名称不能为空".into()));
                }
                let id = sqlx::query(concat!(
                    "INSERT INTO ",
                    $table,
                    " (name, remark) VALUES (?, ?)"
                ))
                .bind(&name)
                .bind(p.remark.as_deref().unwrap_or(""))
                .execute(&state.db)
                .await?
                .last_insert_id() as i64;
                get_one(&state, id).await
            }

            async fn update(
                _auth: AuthUser,
                State(state): State<AppState>,
                Path(id): Path<i64>,
                Json(p): Json<Input>,
            ) -> AppResult<Json<Item>> {
                let name = p.name.trim().to_string();
                if name.is_empty() {
                    return Err(AppError::BadRequest("名称不能为空".into()));
                }
                let result = sqlx::query(concat!(
                    "UPDATE ",
                    $table,
                    " SET name = ?, remark = ? WHERE id = ?"
                ))
                .bind(&name)
                .bind(p.remark.as_deref().unwrap_or(""))
                .bind(id)
                .execute(&state.db)
                .await?;
                if result.rows_affected() == 0 {
                    return Err(AppError::NotFound(concat!($label, " 不存在").to_string()));
                }
                get_one(&state, id).await
            }

            async fn remove(
                _auth: AuthUser,
                State(state): State<AppState>,
                Path(id): Path<i64>,
            ) -> AppResult<axum::http::StatusCode> {
                let result = sqlx::query(concat!("DELETE FROM ", $table, " WHERE id = ?"))
                    .bind(id)
                    .execute(&state.db)
                    .await?;
                if result.rows_affected() == 0 {
                    return Err(AppError::NotFound(concat!($label, " 不存在").to_string()));
                }
                Ok(axum::http::StatusCode::NO_CONTENT)
            }

            async fn get_one(state: &AppState, id: i64) -> AppResult<Json<Item>> {
                let row: Item = sqlx::query_as::<_, Item>(concat!(
                    "SELECT id, name, remark FROM ",
                    $table,
                    " WHERE id = ?"
                ))
                .bind(id)
                .fetch_optional(&state.db)
                .await?
                .ok_or_else(|| AppError::NotFound(concat!($label, " 不存在").to_string()))?;
                Ok(Json(row))
            }
        }
    };
}

meta_module!(units, "units", "单位");
meta_module!(categories, "categories", "分类");