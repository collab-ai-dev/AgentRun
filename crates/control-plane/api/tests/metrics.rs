//! What a scrape states of the snapshot a replica serves from. The families are the process's,
//! so this binary holds one test and no other moves them.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::time::SystemTime;

use agentrun_cp_api::boot::BootSnapshot;
use agentrun_cp_api::config::ServerConfig;
use agentrun_cp_api::metrics::REPLICA_METRICS;
use agentrun_cp_api::transport::RouterTransport;
use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use support::*;
use tower::ServiceExt;

/// The value of `series` in a scrape of `router`.
async fn scraped(router: &Router, series: &str) -> f64 {
    let request = Request::builder()
        .uri("/internal/v1/metrics")
        .header(header::AUTHORIZATION, format!("Bearer {SCRAPER_TOKEN}"))
        .body(Body::empty())
        .unwrap();
    let answer = router.clone().oneshot(request).await.unwrap();
    assert_eq!(answer.status(), StatusCode::OK);
    let bytes = answer.into_body().collect().await.unwrap().to_bytes();
    let text = String::from_utf8(bytes.to_vec()).unwrap();
    text.lines()
        .find_map(|line| line.strip_prefix(series)?.strip_prefix(' '))
        .unwrap_or_else(|| panic!("{series} is missing of:\n{text}"))
        .parse()
        .unwrap()
}

#[tokio::test]
async fn a_scrape_states_how_old_the_replica_s_policy_snapshot_is() {
    const AGE: &str = "agentrun_policy_snapshot_age_seconds";
    REGISTRY.register_collection(&REPLICA_METRICS);
    let cell = Cell::new().await;
    // The store answered this boot.
    assert!(scraped(&cell.router, AGE).await < 1_800.0);
    for source in ["catalog", "store"] {
        let series = format!("agentrun_template_reads_total{{source=\"{source}\"}}");
        assert_eq!(scraped(&cell.router, &series).await, 0.0);
    }

    // A replica that boots from its file while the store is away serves what the file says, as
    // old as the file; the store's next answer makes it new, though nothing changed.
    cell.server.keep_boot_snapshot().await.unwrap();
    let config = ServerConfig::parse(&config_text(cell.dir.path(), "")).unwrap();
    let file = &config.api_server.boot_snapshot_file;
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let kept = BootSnapshot::read(file).unwrap().unwrap();
    kept.snapshot.write(file, "api-0", now - 3_600_000).unwrap();
    let away = RouterTransport::new();
    let server = Cell::boot(config, &away, &cell.secrets, &cell.placer)
        .await
        .unwrap();
    let router = server.router();
    let age = scraped(&router, AGE).await;
    assert!((3_600.0..7_200.0).contains(&age), "{age}");
    server.refresh_policies().await.unwrap_err();
    assert!(scraped(&router, AGE).await >= 3_600.0);
    away.serve(STORE, cell.store.clone());
    assert!(
        !server.refresh_policies().await.unwrap(),
        "nothing is newer"
    );
    assert!(scraped(&router, AGE).await < 1_800.0);
}
