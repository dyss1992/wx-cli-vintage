use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use wx_context::{AccountContext, ContactResolver, ResolveParams, VisibilityIndex};

use super::contacts::build_visibility;
use super::thin_client::{ThinClientCliArgs, ThinClientOptions};
use crate::output::JsonEnvelope;
use crate::util::{
    effective_limit_all, open_db_all, print_cache_stats, print_detection_note, try_remote_or_local,
};
use crate::visibility_projection::project_visible_envelope;
use crate::OutputFormat;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EnrichedFriendRequest {
    pub user_name: String,
    pub display_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avatar_url: Option<String>,
    pub content: String,
    pub requested_at: i64,
    pub expires_at: i64,
    pub scene: i64,
}

#[allow(clippy::too_many_arguments)]
pub fn cmd_friend_requests(
    data_dir: Option<PathBuf>,
    account: Option<String>,
    key: Option<String>,
    limit: usize,
    offset: usize,
    all: bool,
    format: OutputFormat,
    show_hidden: bool,
    server: ThinClientCliArgs,
) -> Result<(), Box<dyn std::error::Error>> {
    let options = ThinClientOptions::resolve_from_process_env(server);
    let effective_limit = effective_limit_all(all, limit);
    let envelope = try_remote_or_local(
        &options,
        |client| {
            let mut query = vec![
                ("limit".to_string(), effective_limit.to_string()),
                ("offset".to_string(), offset.to_string()),
            ];
            if show_hidden {
                query.push(("show_hidden".to_string(), "1".to_string()));
            }
            client.get_json("/api/v1/friend-requests", &query)
        },
        || load_local_friend_requests(data_dir, account, key, effective_limit, offset, show_hidden),
        "friend requests",
    )?;
    print_friend_requests_output(&envelope, format)
}

fn load_local_friend_requests(
    data_dir: Option<PathBuf>,
    account: Option<String>,
    key: Option<String>,
    effective_limit: usize,
    offset: usize,
    show_hidden: bool,
) -> Result<JsonEnvelope<EnrichedFriendRequest>, Box<dyn std::error::Error>> {
    let acct = AccountContext::resolve(&ResolveParams {
        account: account.as_deref(),
        data_dir: data_dir.as_deref(),
        key_hex: key.as_deref(),
    })?;
    print_detection_note(&acct);

    let (db, _cache, stats) = open_db_all(&acct, crate::util::decrypt_progress_callback)?;
    if let Some(ref stats) = stats {
        print_cache_stats(stats);
    }
    let resolver = ContactResolver::build(&db)?;
    let visibility = build_visibility(&acct, &resolver);
    let result = db.query_friend_requests(
        &wx_db::FriendRequestQuery::new(chrono::Utc::now().timestamp())
            .limit(wx_db::MAX_QUERY_LIMIT),
    )?;
    Ok(enrich_and_project(
        result,
        &resolver,
        &visibility,
        effective_limit,
        offset,
        show_hidden,
    ))
}

pub(crate) fn enrich_and_project(
    result: wx_db::QueryResult<wx_db::FriendRequest>,
    resolver: &ContactResolver,
    visibility: &VisibilityIndex,
    limit: usize,
    offset: usize,
    show_hidden: bool,
) -> JsonEnvelope<EnrichedFriendRequest> {
    let envelope = JsonEnvelope::from_query_result(result, wx_db::MAX_QUERY_LIMIT, 0, |request| {
        EnrichedFriendRequest {
            display_name: resolver.display_name(&request.user_name).to_string(),
            avatar_url: resolver.avatar_url(&request.user_name).map(str::to_string),
            user_name: request.user_name,
            content: request.content,
            requested_at: request.requested_at,
            expires_at: request.expires_at,
            scene: request.scene,
        }
    });
    project_visible_envelope(
        envelope.items,
        limit,
        offset,
        &envelope.stats,
        show_hidden,
        |request| visibility.is_hidden_talker(&request.user_name),
    )
}

fn print_friend_requests_output(
    envelope: &JsonEnvelope<EnrichedFriendRequest>,
    format: OutputFormat,
) -> Result<(), Box<dyn std::error::Error>> {
    match format {
        OutputFormat::Json => println!("{}", serde_json::to_string_pretty(envelope)?),
        OutputFormat::Text => {
            for request in &envelope.items {
                let requested_at = format_timestamp(request.requested_at);
                println!(
                    "{requested_at}  {}  {}",
                    request.display_name, request.content
                );
            }
            eprintln!("{} pending friend requests found.", envelope.items.len());
        }
    }
    Ok(())
}

fn format_timestamp(timestamp: i64) -> String {
    chrono::DateTime::from_timestamp(timestamp, 0)
        .map(|value| {
            value
                .with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_default()
}
