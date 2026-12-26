use std::collections::BTreeSet;

use agentrun_metrics::{Registry, TextEncoder};

use super::*;

#[test]
fn every_route_and_every_end_has_a_label_of_its_own() {
    let routes: BTreeSet<&str> = (0..ROUTES).map(Route::name).collect();
    assert_eq!(routes.len(), ROUTES);
    let ends: BTreeSet<&str> = (0..ENDS).map(End::name).collect();
    assert_eq!(ends.len(), ENDS);
    for route in E2bRoute::ALL {
        let name = Route::name(Route::Facade(route).index());
        assert_eq!(name.strip_prefix("e2b_"), Some(route.operation_id()));
    }
    for code in PublicCode::ALL {
        assert_eq!(End::name(End::Refused(*code).index()), code.as_str());
    }
    assert_eq!(Route::name(Route::Unknown.index()), "unknown");
    assert_eq!(End::name(End::Served.index()), "ok");
    assert_eq!(End::name(End::Uncoded.index()), "uncoded");
    assert_eq!(End::name(End::Left.index()), "client_left");
}

#[test]
fn a_scrape_names_the_pairs_that_occurred() {
    static REGISTRY: Registry = Registry::new();
    static COUNTED: Requests = Requests::new();
    REGISTRY.register(&COUNTED);
    let pause = PUBLIC.iter().position(|row| row.name == "pauseSandbox");
    let pause = Route::Public(pause.unwrap());
    COUNTED.count(pause, End::Refused(PublicCode::NotCapturable));
    COUNTED.count(pause, End::Refused(PublicCode::NotCapturable));
    COUNTED.count(Route::Facade(E2bRoute::Create), End::Served);
    let text = TextEncoder::encode_to_string(&REGISTRY);
    let series: Vec<&str> = text
        .lines()
        .filter(|l| l.starts_with("agentrun_api_requests_total{"))
        .collect();
    assert_eq!(
        series,
        [
            "agentrun_api_requests_total{route=\"pauseSandbox\",code=\"not_capturable\"} 2",
            "agentrun_api_requests_total{route=\"e2b_createSandbox\",code=\"ok\"} 1",
        ]
    );
}

#[test]
fn the_lines_of_a_second_are_bounded_and_the_next_one_tells_of_the_rest() {
    let mut lines = Lines::new();
    let now = Instant::now();
    for _ in 0..LINES {
        assert_eq!(lines.take(now), Some(0));
    }
    let same = now + Duration::from_millis(999);
    assert_eq!(lines.take(same), None);
    assert_eq!(lines.take(same), None);
    let next = now + Duration::from_secs(1);
    assert_eq!(lines.take(next), Some(2));
    assert_eq!(lines.take(next), Some(0));
}

#[test]
fn a_request_that_is_dropped_ended_by_its_client() {
    let route = PUBLIC.iter().position(|row| row.name == "listToolkits");
    let route = Route::Public(route.unwrap());
    let left = || REQUESTS.get(route, End::Left);
    let before = left();
    drop(Told::begin(route));
    assert_eq!(left(), before + 1);
    let mut answer = Response::new(axum::body::Body::empty());
    Told::begin(route).answered(&answer);
    assert_eq!(left(), before + 1);
    assert!(REQUESTS.get(route, End::Served) >= 1);
    answer.extensions_mut().insert(PublicCode::NotFound);
    let refused = End::Refused(PublicCode::NotFound);
    let before = REQUESTS.get(route, refused);
    Told::begin(route).answered(&answer);
    assert_eq!(REQUESTS.get(route, refused), before + 1);
}

#[test]
fn a_line_is_a_warning_where_the_server_failed_and_silent_for_a_read() {
    let quick = Duration::from_millis(3);
    let slow = SLOW_READ + quick;
    for class in [RequestClass::Read, RequestClass::List] {
        assert_eq!(class.level(false, quick), Level::DEBUG);
        assert_eq!(class.level(false, slow), Level::WARN);
        assert_eq!(class.level(true, quick), Level::WARN);
    }
    for class in [RequestClass::Verb, RequestClass::Create] {
        // A create may wait for its sandbox that long, and a pause for its archive.
        assert_eq!(class.level(false, slow), Level::INFO);
        assert_eq!(class.level(true, quick), Level::WARN);
    }
}
