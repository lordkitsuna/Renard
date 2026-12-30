//! The comment continuation tokens of recently fetched video details: a
//! `/streams` fetch already reads the video's details, which carry the
//! token of its first comments page, so opening the comments soon after
//! can skip fetching the details again.

use std::time::Duration;

use moka::future::Cache;

/// How long a token is kept.
const TOKEN_TTL: Duration = Duration::from_secs(10 * 60);

/// How many videos' tokens are kept at most.
const MAX_TOKENS: u64 = 2_000;

/// The first comments page of one video: its continuation token and the
/// visitor the token was issued to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CommentToken {
    /// The continuation token of the first comments page.
    pub(crate) ctoken: String,
    /// The visitor data of the details answer that carried the token.
    pub(crate) visitor_data: Option<String>,
}

/// A bounded cache of [`CommentToken`]s keyed by video id, each kept for
/// [`TOKEN_TTL`].
#[derive(Clone)]
pub(crate) struct CommentTokens {
    cache: Cache<String, CommentToken>,
}

impl Default for CommentTokens {
    fn default() -> Self {
        Self::new(MAX_TOKENS, TOKEN_TTL)
    }
}

impl CommentTokens {
    /// A cache of at most `capacity` tokens, each kept for `ttl`.
    pub(crate) fn new(capacity: u64, ttl: Duration) -> Self {
        Self {
            cache: Cache::builder()
                .max_capacity(capacity)
                .time_to_live(ttl)
                .build(),
        }
    }

    /// Keeps the first-page token of `video_id`; a video without one
    /// (comments disabled, or none in the answer) keeps nothing, so its
    /// comments take the full fetch that tells which it is.
    pub(crate) async fn remember(
        &self,
        video_id: &str,
        ctoken: Option<&str>,
        visitor_data: Option<&str>,
    ) {
        let Some(ctoken) = ctoken.filter(|ctoken| !ctoken.is_empty()) else {
            return;
        };
        let token = CommentToken {
            ctoken: ctoken.to_owned(),
            visitor_data: visitor_data.map(str::to_owned),
        };
        self.cache.insert(video_id.to_owned(), token).await;
    }

    /// The kept token of `video_id`, if any.
    pub(crate) async fn get(&self, video_id: &str) -> Option<CommentToken> {
        self.cache.get(video_id).await
    }
}

#[cfg(test)]
#[path = "comment_tokens_tests.rs"]
mod comment_tokens_tests;
