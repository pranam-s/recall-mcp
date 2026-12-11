//! REST API handlers (`/v1/*`, `/healthz`, `/openapi.json`).

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use recall_core::validation;
use recall_core::views::{CompactCaptureSummary, CompactListPage, CompactMemory, CompactRecallHit};
use recall_core::{MemoryUpdate, NewMemory, RecallError, RecallParams, Weights};
use serde::Deserialize;

use crate::error::{ApiJson, HttpError};
use crate::state::AppState;

pub async fn healthz() -> impl IntoResponse {
    Json(serde_json::json!({
        "status": "ok",
        "service": "recall-mcp",
        "version": env!("CARGO_PKG_VERSION"),
    }))
}

pub async fn openapi() -> impl IntoResponse {
    (
        [(axum::http::header::CONTENT_TYPE, "application/json")],
        crate::openapi::DOCUMENT,
    )
}

#[derive(Debug, Deserialize)]
pub struct CreateNamespace {
    pub name: String,
}

pub async fn create_namespace(
    State(state): State<AppState>,
    ApiJson(body): ApiJson<CreateNamespace>,
) -> Result<Response, HttpError> {
    validation::validate_namespace(&body.name)?;
    let ns = state
        .with_store_async(move |store| store.create_namespace(&body.name))
        .await?;
    tracing::info!(namespace = %ns.name, "created namespace via API");
    Ok((StatusCode::CREATED, Json(ns)).into_response())
}

pub async fn list_namespaces(State(state): State<AppState>) -> Result<Response, HttpError> {
    let namespaces = state
        .with_store_async(|store| store.list_namespaces())
        .await?;
    Ok(Json(namespaces).into_response())
}

#[derive(Debug, Default, Deserialize)]
pub struct OutputQuery {
    /// Restore the full record (embedding, namespace_id, pinned, ...).
    #[serde(default)]
    pub include_embedding: bool,
}

pub async fn create_memory(
    State(state): State<AppState>,
    Query(output): Query<OutputQuery>,
    ApiJson(mut body): ApiJson<NewMemory>,
) -> Result<Response, HttpError> {
    validation::validate_namespace(&body.namespace)?;
    validation::validate_text(&body.text)?;
    validation::validate_tags(&body.tags)?;
    validation::validate_source(body.source.as_deref())?;
    validation::validate_embedding(body.embedding.as_deref())?;
    if let Some(id) = &body.id {
        validation::validate_id(id)?;
    }
    // A caller-supplied vector of the wrong length would silently zero every
    // cosine against this store's embedder (the mismatch rule returns 0.0) —
    // reject it instead of accepting silent scoring loss (AR-005).
    if let Some(vec) = &body.embedding
        && vec.len() != state.embedder.dimensions()
    {
        return Err(RecallError::InvalidInput(format!(
            "embedding has {} dims but the configured embedder {:?} produces {}",
            vec.len(),
            state.embedder.name(),
            state.embedder.dimensions()
        ))
        .into());
    }
    // Existence prechecks BEFORE embedding: a missing namespace or a
    // duplicate caller-supplied id is a cheap store lookup, while inference
    // can cost hundreds of milliseconds. Error precedence is unchanged (the
    // insert would report the same errors, just later and expensively).
    {
        let namespace = body.namespace.trim().to_string();
        let existing_id = body.id.clone();
        state
            .with_store_async(move |store| {
                if store.find_namespace(&namespace)?.is_none() {
                    return Err(RecallError::NamespaceNotFound(namespace));
                }
                if let Some(id) = &existing_id
                    && store.get_memory(id)?.is_some()
                {
                    return Err(RecallError::InvalidInput(format!(
                        "memory id already exists: {id}"
                    )));
                }
                Ok(())
            })
            .await?;
    }
    // Embed here when the caller did not supply a vector (imports pass their
    // own). Write-path helper: an embedder failure is a server error, never
    // a stored empty vector or a client-side validation error.
    if body.embedding.is_none() {
        let embedding = state.embed_write_async(body.text.clone()).await?;
        validation::validate_embedding(Some(&embedding))?;
        body.embedding = Some(embedding);
    }
    let memory = state
        .with_store_async(move |store| store.insert_memory(&body))
        .await?;
    tracing::info!(memory_id = %memory.id, namespace = %memory.namespace_id, "created memory via API");
    let payload = if output.include_embedding {
        serde_json::to_value(&memory)?
    } else {
        serde_json::to_value(CompactMemory::from(&memory))?
    };
    Ok((StatusCode::CREATED, Json(payload)).into_response())
}

#[derive(Debug, Deserialize)]
pub struct ListMemoriesQuery {
    pub namespace: Option<String>,
    pub limit: Option<usize>,
    /// Rows to skip (pagination).
    pub offset: Option<usize>,
    /// Restore full records (including embeddings) in the page items.
    #[serde(default)]
    pub include_embedding: bool,
}

pub async fn list_memories(
    State(state): State<AppState>,
    Query(query): Query<ListMemoriesQuery>,
) -> Result<Response, HttpError> {
    if let Some(namespace) = &query.namespace {
        validation::validate_namespace(namespace)?;
    }
    // `page_limit` shares MAX_PAGE_LIMIT with the MCP `list_memories` tool;
    // see its docs for the negative-LIMIT hazard this clamp exists for.
    let limit = crate::page_limit(query.limit, 100);
    let offset = query.offset.unwrap_or(0);
    let include_embedding = query.include_embedding;
    let (memories, total) = state
        .with_store_async(move |store| {
            let total = store.count_memories(query.namespace.as_deref())?;
            let memories = store.list_memories(query.namespace.as_deref(), limit, offset)?;
            std::result::Result::Ok::<_, recall_core::RecallError>((memories, total))
        })
        .await?;
    let page: CompactListPage<serde_json::Value> = if include_embedding {
        CompactListPage::new(
            memories
                .iter()
                .map(serde_json::to_value)
                .collect::<std::result::Result<Vec<_>, _>>()?,
            total,
            limit,
            offset,
        )
    } else {
        CompactListPage::new(
            memories
                .iter()
                .map(|m| serde_json::to_value(CompactMemory::from(m)))
                .collect::<std::result::Result<Vec<_>, _>>()?,
            total,
            limit,
            offset,
        )
    };
    Ok((
        [(
            axum::http::HeaderName::from_static("x-total-count"),
            total.to_string(),
        )],
        Json(page),
    )
        .into_response())
}

pub async fn delete_memory(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response, HttpError> {
    validation::validate_id(&id)?;
    let id_for_error = id.clone();
    let deleted = state
        .with_store_async(move |store| store.delete_memory(&id))
        .await?;
    if deleted {
        Ok(StatusCode::NO_CONTENT.into_response())
    } else {
        Err(RecallError::MemoryNotFound(id_for_error).into())
    }
}

/// Request body for `PATCH /v1/memories/{id}` — every field optional.
#[derive(Debug, Deserialize)]
pub struct UpdateMemoryRequest {
    pub text: Option<String>,
    pub tags: Option<Vec<String>>,
    pub source: Option<String>,
    pub pinned: Option<bool>,
}

pub async fn update_memory(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(output): Query<OutputQuery>,
    ApiJson(body): ApiJson<UpdateMemoryRequest>,
) -> Result<Json<serde_json::Value>, HttpError> {
    validation::validate_id(&id)?;
    if let Some(text) = &body.text {
        validation::validate_text(text)?;
    }
    if let Some(tags) = &body.tags {
        validation::validate_tags(tags)?;
    }
    validation::validate_source(body.source.as_deref())?;
    let mut update = MemoryUpdate {
        text: body.text,
        tags: body.tags,
        source: body.source,
        pinned: body.pinned,
        embedding: None,
    };
    // Existence precheck before re-embedding: an unknown id is a cheap
    // lookup; inference is not.
    if update.text.is_some() {
        let id_for_lookup = id.clone();
        state
            .with_store_async(move |store| {
                if store.get_memory(&id_for_lookup)?.is_none() {
                    return Err(RecallError::MemoryNotFound(id_for_lookup));
                }
                Ok(())
            })
            .await?;
    }
    // Re-embed when the text changes (same policy as create).
    if let Some(text) = &update.text {
        let embedding = state.embed_write_async(text.clone()).await?;
        validation::validate_embedding(Some(&embedding))?;
        update.embedding = Some(embedding);
    }
    let memory = state
        .with_store_async(move |store| store.update_memory(&id, &update))
        .await?;
    tracing::info!(memory_id = %memory.id, "updated memory via API");
    let payload = if output.include_embedding {
        serde_json::to_value(&memory)?
    } else {
        serde_json::to_value(CompactMemory::from(&memory))?
    };
    Ok(Json(payload))
}

/// Standard serde helper: distinguish absent (`None`) from explicit `null` (`Some(None)`).
fn deserialize_double_option<'de, D, T>(de: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::Deserialize<'de>,
{
    serde::Deserialize::deserialize(de).map(Some)
}

/// Request body for `/v1/recall` — all knobs from ARCHITECTURE.md are tunable.
#[derive(Debug, Deserialize)]
pub struct RecallRequest {
    pub namespace: String,
    pub query: String,
    pub k: Option<usize>,
    /// `null` explicitly disables the recency term; absent keeps the 30-day default.
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub tau_days: Option<Option<f64>>,
    pub weights: Option<Weights>,
    pub pinned_boost: Option<f64>,
    /// Restrict hits to memories carrying ALL of these tags.
    pub tags: Option<Vec<String>>,
}

pub async fn recall(
    State(state): State<AppState>,
    Query(output): Query<OutputQuery>,
    ApiJson(body): ApiJson<RecallRequest>,
) -> Result<Json<serde_json::Value>, HttpError> {
    validation::validate_namespace(&body.namespace)?;
    validation::validate_query(&body.query)?;
    let mut params = RecallParams::default();
    if let Some(k) = body.k {
        params.k = k;
    }
    if let Some(tau) = body.tau_days {
        params.tau_days = tau;
    }
    if let Some(w) = body.weights {
        params.weights = w;
    }
    if let Some(boost) = body.pinned_boost {
        params.pinned_boost = boost;
    }
    if let Some(tags) = body.tags {
        params.tags = tags;
    }
    params.validate().map_err(HttpError)?;

    // Namespace existence precheck before embedding the query.
    {
        let namespace = body.namespace.clone();
        state
            .with_store_async(move |store| {
                if store.find_namespace(&namespace)?.is_none() {
                    return Err(RecallError::NamespaceNotFound(namespace));
                }
                Ok(())
            })
            .await?;
    }
    let query_embedding = state.embed_async(body.query.clone()).await?;
    let namespace = body.namespace.clone();
    let query = body.query;
    let hits = state
        .with_store_async(move |store| {
            store.recall(
                &namespace,
                &query,
                Some(&query_embedding),
                &params,
                recall_core::unix_now(),
            )
        })
        .await?;
    tracing::debug!(namespace = %body.namespace, hits = hits.len(), "recall served");
    let payload = if output.include_embedding {
        serde_json::to_value(&hits)?
    } else {
        serde_json::to_value(hits.iter().map(CompactRecallHit::from).collect::<Vec<_>>())?
    };
    Ok(Json(payload))
}

/// Stats plus the embedder identity the web UI (and operators) need to
/// explain why a store was written with particular vectors.
pub async fn stats(State(state): State<AppState>) -> Result<Response, HttpError> {
    let (stats, stamped) = state
        .with_store_async(|store| {
            Ok::<_, recall_core::RecallError>((store.stats()?, store.embedder_meta()?))
        })
        .await?;
    let mut value = serde_json::to_value(stats)?;
    if let Some(object) = value.as_object_mut() {
        // Report the embedder that actually wrote the store's vectors when
        // one is stamped; the configured embedder is only the fallback for
        // unstamped stores.
        let (name, dimensions, fingerprint) = match stamped {
            Some(meta) => (meta.name, meta.dimensions, meta.fingerprint),
            None => (
                state.embedder.name().to_string(),
                state.embedder.dimensions(),
                state.embedder.fingerprint(),
            ),
        };
        object.insert(
            "embedder".into(),
            serde_json::json!({
                "name": name,
                "dimensions": dimensions,
                "fingerprint": fingerprint,
            }),
        );
    }
    Ok(Json(value).into_response())
}

/// Prometheus text exposition (0.0.4): request counters and latencies,
/// embedding timings, and live store gauges. Protected by the API-key
/// middleware like the rest of `/v1/*`.
pub async fn metrics(State(state): State<AppState>) -> Response {
    let stats = state
        .with_store_async(|store| store.stats())
        .await
        .unwrap_or_else(|_| {
            // A failing store still reports the request metrics.
            recall_core::Stats {
                total_namespaces: 0,
                total_memories: 0,
                pinned_memories: 0,
                per_namespace: Vec::new(),
            }
        });
    (
        [(
            axum::http::header::CONTENT_TYPE,
            "text/plain; version=0.0.4; charset=utf-8",
        )],
        state.metrics.render(&stats),
    )
        .into_response()
}

// ---- Capture ingestion (D-018): auto-capture hook ----
// Types and the chunk/embed/commit pipeline live in `crate::capture`, shared
// verbatim with the MCP `capture` tool.

#[derive(Debug, Default, Deserialize)]
pub struct CaptureOutputQuery {
    /// Include every captured record (default: summary only).
    #[serde(default)]
    pub include_memories: bool,
    /// With `include_memories`, return full records including embeddings.
    #[serde(default)]
    pub include_embedding: bool,
}

pub async fn capture(
    State(state): State<AppState>,
    Query(output): Query<CaptureOutputQuery>,
    ApiJson(body): ApiJson<crate::capture::CaptureRequest>,
) -> Result<Response, HttpError> {
    let embedder = state.embedder.clone();
    let prepared =
        tokio::task::spawn_blocking(move || crate::capture::prepare(embedder.as_ref(), &body))
            .await
            .map_err(|e| RecallError::Internal(format!("capture task failed: {e}")))??;
    let namespace = prepared.namespace.clone();
    let captured = state
        .with_store_async(move |store| crate::capture::commit(store, &prepared))
        .await?;
    tracing::info!(
        namespace = %namespace,
        memories = captured.len(),
        "captured transcript via API"
    );
    let summary = CompactCaptureSummary::new(&namespace, &captured);
    let payload = if output.include_memories {
        let memories = if output.include_embedding {
            serde_json::to_value(&captured)?
        } else {
            serde_json::to_value(captured.iter().map(CompactMemory::from).collect::<Vec<_>>())?
        };
        serde_json::json!({
            "namespace": summary.namespace,
            "captured": summary.captured,
            "first_id": summary.first_id,
            "last_id": summary.last_id,
            "memories": memories,
        })
    } else {
        serde_json::to_value(summary)?
    };
    Ok((StatusCode::CREATED, Json(payload)).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    /// Embedder whose every call fails the way OpenAI/ONNX failures surface
    /// through the infallible trait: an empty vector.
    struct EmptyEmbedder;

    impl recall_core::Embedder for EmptyEmbedder {
        fn dimensions(&self) -> usize {
            256
        }
        fn name(&self) -> &'static str {
            "empty-test"
        }
        fn embed(&self, _text: &str) -> Vec<f32> {
            Vec::new()
        }
    }

    fn state_with(embedder: Arc<dyn recall_core::Embedder>) -> AppState {
        let store =
            recall_core::shared(recall_core::SqliteStore::open_in_memory().expect("in-memory db"));
        AppState::new(store, embedder, None)
    }

    fn new_memory(text: &str) -> NewMemory {
        NewMemory {
            namespace: "w".into(),
            text: text.into(),
            tags: vec![],
            source: None,
            pinned: false,
            created_at: None,
            id: None,
            embedding: None,
        }
    }

    #[tokio::test]
    async fn create_with_failing_embedder_is_an_embedder_error_not_a_client_error() {
        let state = state_with(Arc::new(EmptyEmbedder));
        state
            .with_store_async(|store| store.create_namespace("w"))
            .await
            .unwrap();
        let err = create_memory(
            State(state),
            Query(OutputQuery::default()),
            ApiJson(new_memory("hello world")),
        )
        .await
        .unwrap_err();
        assert!(
            matches!(err.0, RecallError::Embedder(_)),
            "write path must surface the embedder failure: {:?}",
            err.0
        );
    }

    #[tokio::test]
    async fn update_with_failing_embedder_is_an_embedder_error() {
        let state = state_with(Arc::new(EmptyEmbedder));
        let memory = state
            .with_store_async(|store| {
                store.create_namespace("w")?;
                store.insert_memory(&new_memory("original text"))
            })
            .await
            .unwrap();
        let err = update_memory(
            State(state),
            Path(memory.id.clone()),
            Query(OutputQuery::default()),
            ApiJson(UpdateMemoryRequest {
                text: Some("rewritten text".into()),
                tags: None,
                source: None,
                pinned: None,
            }),
        )
        .await
        .unwrap_err();
        assert!(
            matches!(err.0, RecallError::Embedder(_)),
            "re-embed failure must surface as an embedder error: {:?}",
            err.0
        );
    }

    #[tokio::test]
    async fn recall_with_failing_embedder_degrades_to_keyword_only() {
        // Recall keeps the degrade path: an empty query embedding simply
        // disables the vector term instead of failing the request.
        let state = state_with(Arc::new(EmptyEmbedder));
        state
            .with_store_async(|store| {
                store.create_namespace("w")?;
                store.insert_memory(&new_memory("deploy the payments service"))
            })
            .await
            .unwrap();
        let hits = recall(
            State(state),
            Query(OutputQuery::default()),
            ApiJson(RecallRequest {
                namespace: "w".into(),
                query: "payments".into(),
                k: None,
                tau_days: None,
                weights: None,
                pinned_boost: None,
                tags: None,
            }),
        )
        .await
        .unwrap();
        let value = hits.0;
        let hits = value.as_array().expect("recall returns a hit array");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0]["text"], "deploy the payments service");
    }

    struct CountingEmbedder {
        calls: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl recall_core::Embedder for CountingEmbedder {
        fn dimensions(&self) -> usize {
            256
        }
        fn name(&self) -> &'static str {
            "counting-test"
        }
        fn embed(&self, _text: &str) -> Vec<f32> {
            self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            vec![0.0; 256]
        }
    }

    fn counting_state() -> (AppState, Arc<std::sync::atomic::AtomicUsize>) {
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let embedder: Arc<dyn recall_core::Embedder> = Arc::new(CountingEmbedder {
            calls: calls.clone(),
        });
        (state_with(embedder), calls)
    }

    fn embed_calls(calls: &Arc<std::sync::atomic::AtomicUsize>) -> usize {
        calls.load(std::sync::atomic::Ordering::SeqCst)
    }

    #[tokio::test]
    async fn create_with_missing_namespace_skips_embedding() {
        let (state, calls) = counting_state();
        let mut body = new_memory("hello world");
        body.namespace = "nope".into();
        let err = create_memory(State(state), Query(OutputQuery::default()), ApiJson(body))
            .await
            .unwrap_err();
        assert!(
            matches!(err.0, RecallError::NamespaceNotFound(_)),
            "got: {:?}",
            err.0
        );
        assert_eq!(
            embed_calls(&calls),
            0,
            "no inference for a missing namespace"
        );
    }

    #[tokio::test]
    async fn create_with_duplicate_id_skips_embedding() {
        let (state, calls) = counting_state();
        state
            .with_store_async(|store| {
                store.create_namespace("w")?;
                store.insert_memory(&NewMemory {
                    id: Some("fixed-id".into()),
                    ..new_memory("already here")
                })
            })
            .await
            .unwrap();
        let mut body = new_memory("hello world");
        body.id = Some("fixed-id".into());
        let err = create_memory(State(state), Query(OutputQuery::default()), ApiJson(body))
            .await
            .unwrap_err();
        assert!(
            matches!(err.0, RecallError::InvalidInput(_)),
            "got: {:?}",
            err.0
        );
        assert_eq!(embed_calls(&calls), 0, "no inference for a duplicate id");
    }

    #[tokio::test]
    async fn update_with_missing_id_skips_embedding() {
        let (state, calls) = counting_state();
        let err = update_memory(
            State(state),
            Path("missing-id".into()),
            Query(OutputQuery::default()),
            ApiJson(UpdateMemoryRequest {
                text: Some("rewritten text".into()),
                tags: None,
                source: None,
                pinned: None,
            }),
        )
        .await
        .unwrap_err();
        assert!(
            matches!(err.0, RecallError::MemoryNotFound(_)),
            "got: {:?}",
            err.0
        );
        assert_eq!(embed_calls(&calls), 0, "no inference for a missing id");
    }

    #[tokio::test]
    async fn stats_reports_the_stamped_embedder_not_the_configured_one() {
        use recall_core::Store as _;
        let state = state_with(Arc::new(recall_core::HashEmbedder::new_256()));
        {
            let guard = state.store.lock().unwrap();
            guard
                .check_embedder(&recall_core::HashEmbedder::new(64).unwrap(), false)
                .unwrap();
        }
        let response = stats(State(state)).await.unwrap();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["embedder"]["dimensions"], 64);
        assert_eq!(value["embedder"]["fingerprint"], "hash-256@64");
    }

    #[tokio::test]
    async fn recall_with_missing_namespace_skips_embedding() {
        let (state, calls) = counting_state();
        let err = recall(
            State(state),
            Query(OutputQuery::default()),
            ApiJson(RecallRequest {
                namespace: "nope".into(),
                query: "payments".into(),
                k: None,
                tau_days: None,
                weights: None,
                pinned_boost: None,
                tags: None,
            }),
        )
        .await
        .unwrap_err();
        assert!(
            matches!(err.0, RecallError::NamespaceNotFound(_)),
            "got: {:?}",
            err.0
        );
        assert_eq!(
            embed_calls(&calls),
            0,
            "no inference for a missing namespace"
        );
    }
}
