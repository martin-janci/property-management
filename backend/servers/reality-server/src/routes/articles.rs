//! Journal/News article routes (UC-13: Reality Portal News).
//!
//! Public article list + detail, comment list and (auth-required) comment creation.
//! GH #1300: comment creation uses `PortalPrincipal` (no org membership needed).

use crate::state::AppState;
use api_core::extractors::PortalPrincipal;
use axum::{
    extract::{DefaultBodyLimit, Path, Query, State},
    http::HeaderMap,
    routing::{get, post},
    Json, Router,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::Row;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Input hygiene constants (H6, M5)
// ---------------------------------------------------------------------------
// Comments are public-write (after auth) but a 100MB body still bloats the
// DB. Mirror the 5000-char cap used elsewhere in this server.
const MAX_COMMENT_BODY_LEN: usize = 5000;
// Maximum size (in bytes) of a comment-create request body. A valid payload
// carries only a `body` string capped at MAX_COMMENT_BODY_LEN chars, so 64 KiB
// comfortably fits the largest legitimate request (5000 UTF-8 chars + JSON
// envelope) while bounding what the server buffers into memory. The char-count
// cap above runs only AFTER `Json(data)` is fully buffered, so without this
// per-route limit the endpoint inherited only the 4 MiB global
// `DefaultBodyLimit` (see `main.rs`) — a wide gap between the ~20 KiB a real
// comment needs and the multi-MiB blob an authenticated client could force the
// server to read first. Mirrors `agent_reviews.rs`'s per-route cap.
const MAX_COMMENT_REQUEST_BODY_BYTES: usize = 64 * 1024;
// Default page size for unauthenticated comment listing. Without a cap a
// popular article DoSs both the API request and the SSR page that renders
// it.
const DEFAULT_COMMENTS_LIMIT: i64 = 50;
const MAX_COMMENTS_LIMIT: i64 = 200;

/// Create articles router.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(list_articles))
        .route("/{slug}", get(get_article))
        .route("/{slug}/comments", get(list_comments))
        .route(
            "/{slug}/comments",
            // Bound the request body this POST will buffer. Tighter than the
            // global 4 MiB cap in main.rs: a comment payload is tiny, so a 413
            // fires at the layer before the handler reads an oversized body into
            // memory (the 5000-char check only runs after the body is buffered).
            // Scoped to the POST so the sibling GET keeps the global limit.
            post(create_comment).layer(DefaultBodyLimit::max(MAX_COMMENT_REQUEST_BODY_BYTES)),
        )
}

/// Article summary (for list view).
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ArticleSummary {
    pub id: Uuid,
    pub slug: String,
    pub title: String,
    pub excerpt: Option<String>,
    pub category: String,
    pub author_name: String,
    pub cover_image_url: Option<String>,
    pub comment_count: i64,
    pub published_at: DateTime<Utc>,
}

/// Related article (for detail view).
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct RelatedArticle {
    pub id: Uuid,
    pub slug: String,
    pub title: String,
    pub cover_image_url: Option<String>,
    pub published_at: DateTime<Utc>,
}

/// Article detail.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ArticleDetail {
    pub id: Uuid,
    pub slug: String,
    pub title: String,
    pub body: String,
    pub excerpt: Option<String>,
    pub category: String,
    pub author_name: String,
    pub author_avatar_url: Option<String>,
    pub cover_image_url: Option<String>,
    pub tags: Option<Vec<String>>,
    pub comment_count: i64,
    pub published_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub related_articles: Vec<RelatedArticle>,
}

/// Article list response.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ArticlesListResponse {
    pub articles: Vec<ArticleSummary>,
    pub total: i64,
    pub page: i64,
    pub per_page: i64,
}

/// Article detail response.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ArticleDetailResponse {
    pub article: ArticleDetail,
}

/// Article comment.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ArticleComment {
    pub id: Uuid,
    pub article_id: Uuid,
    pub author_user_id: Uuid,
    pub author_name: String,
    pub author_avatar_url: Option<String>,
    pub body: String,
    pub created_at: DateTime<Utc>,
}

/// Comments list response.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CommentsResponse {
    pub comments: Vec<ArticleComment>,
    pub total: i64,
}

/// Create comment request.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreateCommentRequest {
    pub body: String,
}

/// Articles list query parameters.
#[derive(Debug, Deserialize, IntoParams)]
pub struct ArticlesQuery {
    pub category: Option<String>,
    pub search: Option<String>,
    pub page: Option<i64>,
    pub per_page: Option<i64>,
}

/// Comments list query parameters (M5: paginate).
#[derive(Debug, Deserialize, IntoParams)]
pub struct CommentsQuery {
    /// Maximum comments to return. Defaults to 50, capped at 200.
    pub limit: Option<i64>,
    /// Number of comments to skip. Defaults to 0.
    pub offset: Option<i64>,
}

/// Build the ILIKE substring pattern for the optional `search` filter.
///
/// The user-supplied `search` term is matched as a substring (`%…%`) against
/// `title`/`excerpt`, but LIKE/ILIKE metacharacters (`%`, `_`, and the `\`
/// escape char) inside the user's own input must be matched *literally* —
/// otherwise `?search=50%` degrades to "match every article" and `?search=a_b`
/// matches `axb`, silently returning the wrong result set on this public,
/// unauthenticated endpoint. Postgres LIKE's default escape character is
/// backslash, so we backslash-escape those three characters (backslash first)
/// before wrapping in the substring wildcards.
fn search_like_pattern(term: &str) -> String {
    // Backslash-escape LIKE metacharacters (backslash first) so user input is
    // matched literally under Postgres ILIKE's default `\` escape character.
    let escaped = term
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    format!("%{escaped}%")
}

/// List articles with optional filters.
#[utoipa::path(
    get,
    path = "/api/v1/articles",
    tag = "Articles",
    params(ArticlesQuery),
    responses(
        (status = 200, description = "Article list", body = ArticlesListResponse)
    )
)]
pub async fn list_articles(
    State(state): State<AppState>,
    Query(query): Query<ArticlesQuery>,
) -> Result<Json<ArticlesListResponse>, (axum::http::StatusCode, String)> {
    let per_page = query.per_page.unwrap_or(20).clamp(1, 100);
    let page = query.page.unwrap_or(1).max(1);
    // Bound the offset like every other list endpoint: an unclamped
    // `?page=<huge>` overflowed `i64` (panic in debug, negative OFFSET -> 500
    // in release) and otherwise forced an arbitrarily deep scan.
    let offset = crate::util::clamp_offset(Some((page - 1).saturating_mul(per_page)));
    let search_pattern = query.search.as_ref().map(|s| search_like_pattern(s));

    let mut conn = state
        .acquire_public_conn()
        .await
        .map_err(|e| crate::util::errors::db_error("database error", e))?;

    let rows = sqlx::query(
        r#"
        SELECT
            a.id,
            a.slug,
            a.title,
            a.excerpt,
            a.category,
            COALESCE(pu.name, 'Editorial Team') AS author_name,
            a.cover_image_url,
            COUNT(ac.id) AS comment_count,
            a.published_at
        FROM reality_articles a
        LEFT JOIN users pu ON pu.id = a.author_user_id AND pu.principal_kind = 'public'
        LEFT JOIN reality_article_comments ac ON ac.article_id = a.id
        WHERE a.published_at <= NOW()
          AND ($1::text IS NULL OR a.category = $1)
          AND ($2::text IS NULL OR (a.title ILIKE $2 OR a.excerpt ILIKE $2))
        GROUP BY a.id, pu.name
        ORDER BY a.published_at DESC
        LIMIT $3 OFFSET $4
        "#,
    )
    .bind(&query.category)
    .bind(&search_pattern)
    .bind(per_page)
    .bind(offset)
    .fetch_all(&mut *conn)
    .await
    .map_err(|e| crate::util::errors::db_error("list articles", e))?;

    let total: i64 = sqlx::query_scalar(
        r#"
        SELECT COUNT(*) FROM reality_articles
        WHERE published_at <= NOW()
          AND ($1::text IS NULL OR category = $1)
          AND ($2::text IS NULL OR (title ILIKE $2 OR excerpt ILIKE $2))
        "#,
    )
    .bind(&query.category)
    .bind(&search_pattern)
    .fetch_one(&mut *conn)
    .await
    .map_err(|e| crate::util::errors::db_error("count articles", e))?;

    let articles: Vec<ArticleSummary> = rows
        .into_iter()
        .map(|r| ArticleSummary {
            id: r.get("id"),
            slug: r.get("slug"),
            title: r.get("title"),
            excerpt: r.get("excerpt"),
            category: r.get("category"),
            author_name: r
                .try_get::<String, _>("author_name")
                .unwrap_or_else(|_| "Editorial Team".to_string()),
            cover_image_url: r.get("cover_image_url"),
            comment_count: r.get("comment_count"),
            published_at: r.get("published_at"),
        })
        .collect();

    Ok(Json(ArticlesListResponse {
        articles,
        total,
        page,
        per_page,
    }))
}

/// Get article detail by slug.
#[utoipa::path(
    get,
    path = "/api/v1/articles/{slug}",
    tag = "Articles",
    params(("slug" = String, Path, description = "Article URL slug")),
    responses(
        (status = 200, description = "Article detail", body = ArticleDetailResponse),
        (status = 404, description = "Article not found")
    )
)]
pub async fn get_article(
    State(state): State<AppState>,
    Path(slug): Path<String>,
) -> Result<Json<ArticleDetailResponse>, (axum::http::StatusCode, String)> {
    let mut conn = state
        .acquire_public_conn()
        .await
        .map_err(|e| crate::util::errors::db_error("database error", e))?;

    let row = sqlx::query(
        r#"
        SELECT
            a.id, a.slug, a.title, a.body, a.excerpt, a.category,
            COALESCE(pu.name, 'Editorial Team') AS author_name,
            pu.profile_image_url AS author_avatar_url,
            a.cover_image_url, a.tags,
            COUNT(ac.id) AS comment_count,
            a.published_at, a.updated_at
        FROM reality_articles a
        LEFT JOIN users pu ON pu.id = a.author_user_id AND pu.principal_kind = 'public'
        LEFT JOIN reality_article_comments ac ON ac.article_id = a.id
        WHERE a.slug = $1 AND a.published_at <= NOW()
        GROUP BY a.id, pu.name, pu.profile_image_url
        "#,
    )
    .bind(&slug)
    .fetch_optional(&mut *conn)
    .await
    .map_err(|e| crate::util::errors::db_error("get article", e))?
    .ok_or_else(|| {
        (
            axum::http::StatusCode::NOT_FOUND,
            "Article not found".to_string(),
        )
    })?;

    let category: String = row.get("category");

    // Fetch related articles (same category, different slug, latest 3)
    let related_rows = sqlx::query(
        r#"
        SELECT id, slug, title, cover_image_url, published_at
        FROM reality_articles
        WHERE category = $1 AND slug != $2 AND published_at <= NOW()
        ORDER BY published_at DESC
        LIMIT 3
        "#,
    )
    .bind(&category)
    .bind(&slug)
    .fetch_all(&mut *conn)
    .await
    .map_err(|e| crate::util::errors::db_error("fetch related articles", e))?;

    let related_articles: Vec<RelatedArticle> = related_rows
        .into_iter()
        .map(|r| RelatedArticle {
            id: r.get("id"),
            slug: r.get("slug"),
            title: r.get("title"),
            cover_image_url: r.get("cover_image_url"),
            published_at: r.get("published_at"),
        })
        .collect();

    let tags_json: Option<serde_json::Value> = row.get("tags");
    let tags: Option<Vec<String>> = tags_json.and_then(|v| serde_json::from_value(v).ok());

    let article = ArticleDetail {
        id: row.get("id"),
        slug: row.get("slug"),
        title: row.get("title"),
        body: row.get("body"),
        excerpt: row.get("excerpt"),
        category,
        author_name: row
            .try_get::<String, _>("author_name")
            .unwrap_or_else(|_| "Editorial Team".to_string()),
        author_avatar_url: row.get("author_avatar_url"),
        cover_image_url: row.get("cover_image_url"),
        tags,
        comment_count: row.get("comment_count"),
        published_at: row.get("published_at"),
        updated_at: row.get("updated_at"),
        related_articles,
    };

    Ok(Json(ArticleDetailResponse { article }))
}

/// List comments for an article (paginated — M5).
#[utoipa::path(
    get,
    path = "/api/v1/articles/{slug}/comments",
    tag = "Articles",
    params(
        ("slug" = String, Path, description = "Article URL slug"),
        CommentsQuery,
    ),
    responses(
        (status = 200, description = "Comment list", body = CommentsResponse),
        (status = 404, description = "Article not found")
    )
)]
pub async fn list_comments(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    Query(query): Query<CommentsQuery>,
) -> Result<Json<CommentsResponse>, (axum::http::StatusCode, String)> {
    let limit = query
        .limit
        .unwrap_or(DEFAULT_COMMENTS_LIMIT)
        .clamp(1, MAX_COMMENTS_LIMIT);
    let offset = crate::util::clamp_offset(query.offset);

    let mut conn = state
        .acquire_public_conn()
        .await
        .map_err(|e| crate::util::errors::db_error("database error", e))?;

    // Resolve article ID
    let article_id: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM reality_articles WHERE slug = $1 AND published_at <= NOW()",
    )
    .bind(&slug)
    .fetch_optional(&mut *conn)
    .await
    .map_err(|e| crate::util::errors::db_error("database error", e))?;

    let article_id = article_id.ok_or_else(|| {
        (
            axum::http::StatusCode::NOT_FOUND,
            "Article not found".to_string(),
        )
    })?;

    // COUNT(*) OVER () returns the unfiltered total alongside each page row
    // so we get the real total without a second round-trip.
    let rows = sqlx::query(
        r#"
        SELECT
            ac.id, ac.article_id, ac.author_user_id,
            COALESCE(pu.name, 'Anonymous') AS author_name,
            pu.profile_image_url AS author_avatar_url,
            ac.body, ac.created_at,
            COUNT(*) OVER () AS total_count
        FROM reality_article_comments ac
        LEFT JOIN users pu ON pu.id = ac.author_user_id AND pu.principal_kind = 'public'
        WHERE ac.article_id = $1
        ORDER BY ac.created_at ASC
        LIMIT $2 OFFSET $3
        "#,
    )
    .bind(article_id)
    .bind(limit)
    .bind(offset)
    .fetch_all(&mut *conn)
    .await
    .map_err(|e| crate::util::errors::db_error("list comments", e))?;

    let total: i64 = rows
        .first()
        .map(|r| r.get::<i64, _>("total_count"))
        .unwrap_or(0);

    let comments: Vec<ArticleComment> = rows
        .into_iter()
        .map(|r| ArticleComment {
            id: r.get("id"),
            article_id: r.get("article_id"),
            author_user_id: r.get("author_user_id"),
            author_name: r
                .try_get::<String, _>("author_name")
                .unwrap_or_else(|_| "Anonymous".to_string()),
            author_avatar_url: r.get("author_avatar_url"),
            body: r.get("body"),
            created_at: r.get("created_at"),
        })
        .collect();

    Ok(Json(CommentsResponse { comments, total }))
}

/// Enforce the per-IP article-comment throttle. Returns `Err(429)` once the
/// client has exceeded its quota (`AppState::comment_rate_limiters`), so a single
/// authenticated portal account cannot flood an article with an unbounded stream
/// of comments.
///
/// Reuses the existing, already-reviewed rate-limit mechanism rather than
/// inventing a parallel one: the same `TenantRateLimiterSet` the anonymous
/// inquiry/view/login/price-map throttles use, keyed on the same spoof-resistant
/// client-IP hash (`crate::routes::inquiries::client_ip_bucket`).
async fn enforce_comment_rate_limit(
    limiters: &api_core::middleware::TenantRateLimiterSet,
    headers: &HeaderMap,
    trusted_hops: usize,
) -> Result<(), (axum::http::StatusCode, String)> {
    use api_core::middleware::RateLimitDecision;
    let key = crate::routes::inquiries::client_ip_bucket(headers, trusted_hops);
    match limiters.check(key).await {
        RateLimitDecision::Allow => Ok(()),
        RateLimitDecision::DenyTooManyRequests => {
            tracing::warn!("Article comment rate limit tripped");
            Err((
                axum::http::StatusCode::TOO_MANY_REQUESTS,
                "Too many comments. Please try again in a minute.".to_string(),
            ))
        }
    }
}

/// Create a comment on an article (requires authentication).
#[utoipa::path(
    post,
    path = "/api/v1/articles/{slug}/comments",
    tag = "Articles",
    params(("slug" = String, Path, description = "Article URL slug")),
    request_body = CreateCommentRequest,
    responses(
        (status = 201, description = "Comment created", body = ArticleComment),
        (status = 400, description = "Empty comment body"),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Article not found"),
        (status = 429, description = "Too many comments")
    ),
    security(("session_token" = []))
)]
pub async fn create_comment(
    State(state): State<AppState>,
    principal: PortalPrincipal,
    Path(slug): Path<String>,
    headers: HeaderMap,
    Json(data): Json<CreateCommentRequest>,
) -> Result<(axum::http::StatusCode, Json<ArticleComment>), (axum::http::StatusCode, String)> {
    // Flood throttle: reject once this client's per-IP comment quota in the
    // rolling window is exhausted, BEFORE any validation or DB work, so a single
    // authenticated account cannot spam an article unbounded. Keyed per client-IP
    // bucket so one abuser cannot starve other users' ability to comment.
    enforce_comment_rate_limit(
        &state.comment_rate_limiters,
        &headers,
        state.inquiry_trusted_proxy_hops,
    )
    .await?;

    if data.body.trim().is_empty() {
        return Err((
            axum::http::StatusCode::BAD_REQUEST,
            "Comment body cannot be empty".to_string(),
        ));
    }
    if data.body.chars().count() > MAX_COMMENT_BODY_LEN {
        return Err((
            axum::http::StatusCode::BAD_REQUEST,
            format!(
                "Comment body must be at most {} characters",
                MAX_COMMENT_BODY_LEN
            ),
        ));
    }

    let mut conn = state
        .acquire_public_conn()
        .await
        .map_err(|e| crate::util::errors::db_error("database error", e))?;

    let article_id: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM reality_articles WHERE slug = $1 AND published_at <= NOW()",
    )
    .bind(&slug)
    .fetch_optional(&mut *conn)
    .await
    .map_err(|e| crate::util::errors::db_error("database error", e))?;

    let article_id = article_id.ok_or_else(|| {
        (
            axum::http::StatusCode::NOT_FOUND,
            "Article not found".to_string(),
        )
    })?;

    // Get author info
    // Phase 6: reads from `users` (portal_users dropped in migration 00148).
    let author_name: String =
        sqlx::query_scalar("SELECT name FROM users WHERE id = $1 AND principal_kind = 'public'")
            .bind(principal.user_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(|e| crate::util::errors::db_error("get author name", e))?
            .flatten()
            .unwrap_or_else(|| "Anonymous".to_string());

    let author_avatar_url: Option<String> = sqlx::query_scalar(
        "SELECT profile_image_url FROM users WHERE id = $1 AND principal_kind = 'public'",
    )
    .bind(principal.user_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(|e| crate::util::errors::db_error("get avatar", e))?
    .flatten();

    let row = sqlx::query(
        r#"
        INSERT INTO reality_article_comments (article_id, author_user_id, body)
        VALUES ($1, $2, $3)
        RETURNING id, article_id, author_user_id, body, created_at
        "#,
    )
    .bind(article_id)
    .bind(principal.user_id)
    .bind(&data.body)
    .fetch_one(&mut *conn)
    .await
    .map_err(|e| crate::util::errors::db_error("create comment", e))?;

    let comment = ArticleComment {
        id: row.get("id"),
        article_id: row.get("article_id"),
        author_user_id: row.get("author_user_id"),
        author_name,
        author_avatar_url,
        body: row.get("body"),
        created_at: row.get("created_at"),
    };

    Ok((axum::http::StatusCode::CREATED, Json(comment)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Regression: the `search` substring filter must treat LIKE/ILIKE
    /// metacharacters in the *user's* input literally. Before the escape fix,
    /// `?search=50%` built the pattern `%50%%` — where the embedded `%` is a
    /// wildcard — so the filter matched every article instead of the literal
    /// "50%", and `?search=a_b` matched `axb`. The public, unauthenticated
    /// endpoint then returned a wrong (over-broad) result set. After the fix
    /// the metacharacters are backslash-escaped and only plain substrings pass
    /// through unchanged.
    #[test]
    fn search_like_pattern_escapes_like_metacharacters() {
        // Plain input is unchanged — backward-compatible substring match.
        assert_eq!(search_like_pattern("bratislava"), "%bratislava%");
        // `%` and `_` in user input must be escaped so they match literally.
        assert_eq!(search_like_pattern("50%"), "%50\\%%");
        assert_eq!(search_like_pattern("a_b"), "%a\\_b%");
        // The escape character itself must be escaped first.
        assert_eq!(search_like_pattern("c:\\d"), "%c:\\\\d%");
    }

    /// Rate-limit regression (code-review finding
    /// `code-review-reality-server-article-comment-no-throttle`): the
    /// authenticated article-comment POST MUST throttle repeated writes from one
    /// client so a single portal account cannot flood an article with an
    /// unbounded stream of comments. Before the fix the endpoint enforced only an
    /// empty-body check and a 5000-char cap — no per-client limiter — so it
    /// happily accepted comment after comment. `enforce_comment_rate_limit` now
    /// denies with HTTP 429 once the per-IP quota in the rolling window is
    /// exceeded. Genuinely red before the fix (no enforcement path existed),
    /// green after.
    #[tokio::test]
    async fn comment_enforcement_blocks_after_quota() {
        use api_core::middleware::TenantRateLimiterSet;
        use axum::http::{HeaderMap, StatusCode};

        // Low quota so the governor burst is exhausted quickly and
        // deterministically (mirrors the inquiry/view/login throttle tests).
        let limiters = TenantRateLimiterSet::with_default(5);
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-for", "198.51.100.42".parse().unwrap());

        let mut allowed = 0u32;
        let mut blocked = 0u32;
        for _ in 0..50 {
            match enforce_comment_rate_limit(&limiters, &headers, 1).await {
                Ok(()) => allowed += 1,
                Err((status, _)) => {
                    assert_eq!(
                        status,
                        StatusCode::TOO_MANY_REQUESTS,
                        "comment throttle must reject with HTTP 429"
                    );
                    blocked += 1;
                }
            }
        }
        assert!(
            allowed > 0,
            "early comments within the quota must be allowed"
        );
        assert!(
            blocked > 0,
            "a flood of comments from one IP must eventually be blocked \
             (regression guard: with no throttle the endpoint never blocks)"
        );
    }

    /// Distinct clients must not share a budget: one IP exhausting its quota
    /// cannot block another IP's comments (keying is per client-IP bucket).
    #[tokio::test]
    async fn comment_throttle_is_per_client() {
        use api_core::middleware::TenantRateLimiterSet;
        use axum::http::HeaderMap;

        let limiters = TenantRateLimiterSet::with_default(3);
        let mut a = HeaderMap::new();
        a.insert("x-forwarded-for", "203.0.113.7".parse().unwrap());
        // Exhaust client A's budget.
        for _ in 0..50 {
            let _ = enforce_comment_rate_limit(&limiters, &a, 1).await;
        }
        assert!(
            enforce_comment_rate_limit(&limiters, &a, 1).await.is_err(),
            "client A must be blocked after exhausting its quota"
        );
        // A different source IP still gets a fresh budget.
        let mut b = HeaderMap::new();
        b.insert("x-forwarded-for", "203.0.113.200".parse().unwrap());
        assert!(
            enforce_comment_rate_limit(&limiters, &b, 1).await.is_ok(),
            "a different client IP must not inherit A's exhausted budget"
        );
    }
}
