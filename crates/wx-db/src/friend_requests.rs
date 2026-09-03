use rusqlite::params;
use serde::{Deserialize, Serialize};

use crate::error::DbError;
use crate::model::{effective_limit, QueryResult, QueryStats};
use crate::open::WechatDb;

const FRIEND_REQUEST_TYPE: i64 = 37;

/// WeChat keeps an incoming friend request actionable for three days.
pub const FRIEND_REQUEST_VALIDITY_SECS: i64 = 3 * 24 * 60 * 60;

/// A currently actionable incoming friend request.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FriendRequest {
    /// The applicant's unique WeChat user name.
    pub user_name: String,
    /// Verification message supplied by the applicant.
    pub content: String,
    /// Unix timestamp when the request was received.
    pub requested_at: i64,
    /// Unix timestamp after which the request is no longer actionable.
    pub expires_at: i64,
    /// WeChat source scene code (for example, account search or QR scan).
    pub scene: i64,
}

/// Parameters for listing currently actionable incoming friend requests.
#[derive(Debug, Clone)]
pub struct FriendRequestQuery {
    /// Reference time used to evaluate the three-day validity window.
    pub as_of: i64,
    /// Maximum number of results. Zero uses the shared default query limit.
    pub limit: usize,
    /// Number of matching results to skip.
    pub offset: usize,
}

impl FriendRequestQuery {
    /// Create a pending-request query evaluated at the supplied Unix timestamp.
    pub const fn new(as_of: i64) -> Self {
        Self {
            as_of,
            limit: 0,
            offset: 0,
        }
    }

    /// Set the maximum number of results.
    pub const fn limit(mut self, limit: usize) -> Self {
        self.limit = limit;
        self
    }

    /// Set the pagination offset.
    pub const fn offset(mut self, offset: usize) -> Self {
        self.offset = offset;
        self
    }
}

impl WechatDb {
    /// List incoming friend requests that are still valid and not yet accepted.
    pub fn query_friend_requests(
        &self,
        query: &FriendRequestQuery,
    ) -> Result<QueryResult<FriendRequest>, DbError> {
        let general = self.general_conn.as_ref().ok_or_else(|| {
            DbError::NotFound("general/general.db is required for friend requests".into())
        })?;
        let cutoff = query.as_of.saturating_sub(FRIEND_REQUEST_VALIDITY_SECS);
        let scanned_raw = general.query_row("SELECT COUNT(*) FROM FMessageTable", [], |row| {
            row.get::<_, i64>(0)
        })?;
        let scanned = usize::try_from(scanned_raw).unwrap_or(usize::MAX);

        let mut stmt = general.prepare(
            "SELECT f.user_name_, f.content_, f.timestamp_, COALESCE(f.scene_, 0) \
             FROM FMessageTable f \
             WHERE f.type_ = ?1 \
               AND f.is_sender_ = 0 \
               AND f.timestamp_ BETWEEN ?2 AND ?3 \
               AND LENGTH(COALESCE(f.ticket_, '')) > 0 \
               AND f.rowid = ( \
                   SELECT latest.rowid FROM FMessageTable latest \
                   WHERE latest.user_name_ = f.user_name_ \
                   ORDER BY latest.timestamp_ DESC, latest.rowid DESC LIMIT 1 \
               ) \
             ORDER BY f.timestamp_ DESC, f.rowid DESC",
        )?;
        let rows = stmt.query_map(params![FRIEND_REQUEST_TYPE, cutoff, query.as_of], |row| {
            let requested_at = row.get::<_, i64>(2)?;
            Ok(FriendRequest {
                user_name: row.get(0)?,
                content: row.get::<_, String>(1).unwrap_or_default(),
                requested_at,
                expires_at: requested_at.saturating_add(FRIEND_REQUEST_VALIDITY_SECS),
                scene: row.get(3)?,
            })
        })?;

        let mut pending = Vec::new();
        for row in rows {
            let request = row?;
            if self.contact_is_pending(&request.user_name)? {
                pending.push(request);
            }
        }
        let total = pending.len();
        let items = pending
            .into_iter()
            .skip(query.offset)
            .take(effective_limit(query.limit))
            .collect();

        Ok(QueryResult {
            items,
            stats: QueryStats {
                total_rows: scanned,
                filtered_count: Some(total),
                skipped: 0,
            },
        })
    }

    fn contact_is_pending(&self, user_name: &str) -> Result<bool, DbError> {
        let status = self.contact_conn.query_row(
            "SELECT local_type, flag, delete_flag FROM contact WHERE username = ?1 LIMIT 1",
            params![user_name],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                ))
            },
        );
        match status {
            Ok((local_type, flag, delete_flag)) => {
                Ok(local_type == 0 && flag == 0 && delete_flag == 0)
            }
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(false),
            Err(error) => Err(error.into()),
        }
    }
}
