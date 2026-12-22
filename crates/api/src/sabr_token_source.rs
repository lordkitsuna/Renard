//! The SABR session's PO-token minter (web-1): asks the extractor for a
//! newly minted content token for the stream's video when YouTube refuses
//! the current one mid-stream.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use extractor::Extractor;
use model::video_id::VideoId;

/// Mints through `extractor` for one video; tokens are decoded to the
/// bytes the session sends ([`sabr::po_token_bytes`]).
pub(crate) struct ExtractorTokenSource<E> {
    extractor: Arc<E>,
    video_id: VideoId,
}

impl<E> ExtractorTokenSource<E> {
    pub(crate) fn new(extractor: Arc<E>, video_id: VideoId) -> Self {
        Self {
            extractor,
            video_id,
        }
    }
}

impl<E> sabr::PoTokenSource for ExtractorTokenSource<E>
where
    E: Extractor + Send + Sync + 'static,
{
    fn mint(&self) -> Pin<Box<dyn Future<Output = Option<Vec<u8>>> + Send + '_>> {
        Box::pin(async move {
            self.extractor
                .fresh_po_token(&self.video_id)
                .await
                .map(|token| sabr::po_token_bytes(token.expose()))
        })
    }
}
