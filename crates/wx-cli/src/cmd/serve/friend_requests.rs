use std::sync::Arc;

use axum::extract::{Query, State};
use axum::response::IntoResponse;
use axum::Json;
use serde::Deserialize;

use crate::cmd::friend_requests::enrich_and_project;

use super::error::ServeError;
use super::state::AppState;

fn default_limit() -> usize {
    20
}

#[derive(Deserialize)]
pub struct FriendRequestParams {
    #[serde(default = "default_limit")]
    limit: usize,
    #[serde(default)]
    offset: usize,
    show_hidden: Option<String>,
}

pub async fn handler_friend_requests(
    State(state): State<Arc<AppState>>,
    Query(params): Query<FriendRequestParams>,
) -> Result<impl IntoResponse, ServeError> {
    let db = Arc::clone(&state.db);
    let resolver = Arc::clone(&state.resolver);
    let visibility = Arc::clone(&state.visibility);
    let limit = wx_db::effective_limit(params.limit);
    let offset = params.offset;
    let show_hidden = matches!(params.show_hidden.as_deref(), Some("1") | Some("true"));

    let result = tokio::task::spawn_blocking(move || {
        let guard = db
            .lock()
            .map_err(|error| ServeError::Internal(error.to_string()))?;
        let result = guard
            .query_friend_requests(
                &wx_db::FriendRequestQuery::new(chrono::Utc::now().timestamp())
                    .limit(wx_db::MAX_QUERY_LIMIT),
            )
            .map_err(|error| ServeError::Db(error.to_string()))?;
        Ok::<_, ServeError>(enrich_and_project(
            result,
            &resolver,
            &visibility,
            limit,
            offset,
            show_hidden,
        ))
    })
    .await
    .map_err(|error| ServeError::Internal(error.to_string()))??;

    Ok(Json(result))
}
