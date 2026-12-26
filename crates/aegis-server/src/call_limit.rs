//! Ends a call that takes longer than [`call_limit`](aegis_proto::call_limit)
//! allows for its path.

use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};

use tower::{BoxError, Layer, Service};

/// Limits every call by its path.
#[derive(Clone, Copy, Debug, Default)]
pub struct CallLimitLayer;

impl<S> Layer<S> for CallLimitLayer {
    type Service = CallLimit<S>;

    fn layer(&self, inner: S) -> CallLimit<S> {
        CallLimit { inner }
    }
}

/// The service [`CallLimitLayer`] builds.
#[derive(Clone, Debug)]
pub struct CallLimit<S> {
    inner: S,
}

impl<S, B, R> Service<http::Request<B>> for CallLimit<S>
where
    S: Service<http::Request<B>, Response = R>,
    S::Error: Into<BoxError>,
    S::Future: Send + 'static,
    R: Send + 'static,
{
    type Response = R;
    type Error = BoxError;
    type Future = Pin<Box<dyn Future<Output = Result<R, BoxError>> + Send>>;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), BoxError>> {
        self.inner.poll_ready(cx).map_err(Into::into)
    }

    fn call(&mut self, request: http::Request<B>) -> Self::Future {
        let limit = aegis_proto::call_limit(request.uri().path());
        let call = self.inner.call(request);
        Box::pin(async move {
            match tokio::time::timeout(limit, call).await {
                Ok(done) => done.map_err(Into::into),
                // tonic turns this into the status its own limit gives.
                Err(_) => Err(tonic::TimeoutExpired(()).into()),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tower::ServiceExt as _;

    use super::*;

    #[tokio::test(start_paused = true)]
    async fn only_a_language_model_gets_minutes() {
        let slow = |seconds| {
            CallLimitLayer.layer(tower::service_fn(move |_: http::Request<()>| async move {
                tokio::time::sleep(Duration::from_secs(seconds)).await;
                Ok::<_, BoxError>(())
            }))
        };
        let call = |method: &str| {
            http::Request::builder()
                .uri(format!("http://x/aegis.v1.Aegis/{method}"))
                .body(())
                .expect("request")
        };
        assert!(slow(29).oneshot(call("SubmitOps")).await.is_ok());
        assert!(slow(31).oneshot(call("SubmitOps")).await.is_err());
        assert!(slow(31).oneshot(call("SetAiProvider")).await.is_err());
        for method in [
            "DraftAiDamage",
            "SuggestAiThreats",
            "DraftAiRatingRationale",
            "DraftAiReportSummary",
            "ProposeAiMissed",
            "TranslateAiDescription",
        ] {
            assert!(slow(200).oneshot(call(method)).await.is_ok(), "{method}");
            assert!(slow(301).oneshot(call(method)).await.is_err(), "{method}");
        }
    }
}
