use super::*;

fn restore(start: Instant, began_ms: u64, span_ms: u64) -> Restore {
    let began = start + Duration::from_millis(began_ms);
    Restore {
        began,
        ended: began + Duration::from_millis(span_ms),
        ok: true,
        status: 200,
        reason: None,
        usable: None,
    }
}

/// A restore whose guest answered its first command `usable_ms` after the send.
fn followed(start: Instant, began_ms: u64, span_ms: u64, usable_ms: u64) -> Restore {
    let one = restore(start, began_ms, span_ms);
    Restore {
        usable: Some(Ok(one.began + Duration::from_millis(usable_ms))),
        ..one
    }
}

#[test]
fn the_first_wave_is_taken_in_the_order_restores_began() {
    let start = Instant::now();
    // 300 restores: the first 240 to begin are slow (100 ms), the rest fast (10 ms), so in the
    // order they ended the fast ones come first.
    let mut restores: Vec<Restore> = (0..240).map(|n| restore(start, n, 100)).collect();
    restores.extend((240..300).map(|n| restore(start, n, 10)));
    restores.reverse();
    let burst = BurstReport::of(&restores);
    assert_eq!(burst.width, 300);
    assert_eq!(burst.first_wave.count, 240);
    assert_eq!(burst.first_wave.max_us, 100_000);
    assert_eq!(burst.rest.count, 60);
    assert_eq!(burst.rest.max_us, 10_000);
    assert_eq!(
        burst.burst_wall_us, 100_000,
        "the wall is the slowest restore"
    );
    assert_eq!(burst.fastest_us, 10_000);
}

#[test]
fn a_failed_restore_counts_apart_and_names_its_reason() {
    let start = Instant::now();
    let mut restores = vec![restore(start, 0, 5)];
    restores.push(Restore {
        ok: false,
        status: 503,
        reason: Some("503: draining".to_owned()),
        ..restore(start, 1, 1)
    });
    let burst = BurstReport::of(&restores);
    assert_eq!((burst.ok, burst.failed), (1, 1));
    assert_eq!(burst.failures, vec!["503: draining".to_owned()]);
    assert_eq!(burst.failed_by_status.get(&503), Some(&1));
    assert_eq!(burst.restores.count, 1);
}

#[test]
fn the_text_names_the_headline_numbers() {
    let start = Instant::now();
    let mut burst = BurstReport::of(&[restore(start, 0, 12)]);
    burst.counters.insert("bytes_fetched".to_owned(), 4096.0);
    let report = OriginReport {
        schema: SCHEMA,
        cell: Some("c1".to_owned()),
        bursts: vec![burst],
        ..OriginReport::default()
    };
    let text = text(&report);
    assert!(
        text.starts_with("cold cell c1: 0 checkpoint(s), 1 burst(s)"),
        "{text}"
    );
    assert!(text.contains("wall 12.0 fastest 12.0"), "{text}");
    assert!(text.contains("bytes_fetched: 4096"), "{text}");
}

#[test]
fn a_restore_s_usable_time_runs_from_its_send_to_its_guest_s_first_answer() {
    let start = Instant::now();
    let mut restores = vec![followed(start, 0, 10, 15), followed(start, 1, 20, 40)];
    restores.push(Restore {
        usable: Some(Err("the guest agent did not answer".to_owned())),
        ..restore(start, 2, 30)
    });
    let burst = BurstReport::of(&restores);
    let usable = burst.usable.as_ref().unwrap();
    assert_eq!(usable.count, 2);
    assert_eq!((usable.min_us, usable.max_us), (15_000, 40_000));
    assert_eq!(burst.usable_failed, 1);
    assert!(
        burst.failed_any(),
        "a guest that never answered fails the burst"
    );
    assert!(
        burst
            .failures
            .contains(&"usable: the guest agent did not answer".to_owned())
    );
    let unfollowed = BurstReport::of(&[restore(start, 0, 10)]);
    assert!(unfollowed.usable.is_none());
    assert!(!unfollowed.failed_any());
}

#[test]
fn the_summary_is_what_the_population_tables_read() {
    let start = Instant::now();
    let bursts: Vec<BurstReport> = (1..=4)
        .map(|n| {
            let mut burst = BurstReport::of(&[
                followed(start, 0, 10 * n, 12 * n),
                followed(start, 0, 20 * n, 25 * n),
            ]);
            burst.read_back = Some(Population::of(&[Duration::from_millis(n)]));
            burst
        })
        .collect();
    let mut report = OriginReport {
        bursts,
        placed: Some(PlacedReport {
            sent: 2,
            usable: Some(Population::of(&[
                Duration::from_millis(300),
                Duration::from_millis(500),
            ])),
            ..PlacedReport::default()
        }),
        ..OriginReport::default()
    };
    report.summarize();
    assert_eq!(report.samples, 4);
    let walls = report.restore_us.unwrap();
    assert_eq!((walls.count, walls.p50, walls.max), (4, 40_000, 80_000));
    let each = report.burst_restore_us.unwrap();
    assert_eq!((each.count, each.min, each.max), (8, 10_000, 80_000));
    let usable = report.usable_us.unwrap();
    assert_eq!((usable.count, usable.max), (8, 100_000));
    assert_eq!(report.read_back_us.unwrap().count, 4);
    let placed = report.placed_usable_us.unwrap();
    assert_eq!(
        (placed.count, placed.p50, placed.max),
        (2, 300_000, 500_000)
    );
    let json = serde_json::to_value(&report).unwrap();
    for field in [
        "samples",
        "restore_us",
        "burst_restore_us",
        "usable_us",
        "read_back_us",
        "placed_usable_us",
    ] {
        assert!(!json[field].is_null(), "{field}");
    }
    assert_eq!(json["restore_us"]["p99"], 80_000);
    assert!(!report.failed_any());
}

#[test]
fn a_failed_check_of_any_kind_fails_the_run() {
    let failing = [
        OriginReport {
            placed: Some(PlacedReport {
                wrong_template: 1,
                ..PlacedReport::default()
            }),
            ..OriginReport::default()
        },
        OriginReport {
            control_outage: Some(ControlOutageReport {
                failures: vec!["1 of 4 VMMs ended".to_owned()],
                ..ControlOutageReport::default()
            }),
            ..OriginReport::default()
        },
        OriginReport {
            recapture: Some(RecaptureReport {
                mismatch: Some("held another fill".to_owned()),
                ..RecaptureReport::default()
            }),
            ..OriginReport::default()
        },
    ];
    for report in failing {
        assert!(report.failed_any(), "{report:?}");
    }
    let mut empty = OriginReport::default();
    empty.summarize();
    assert_eq!(empty.samples, 0);
    assert!(empty.restore_us.is_none() && empty.placed_usable_us.is_none());
}

#[test]
fn the_text_names_the_peak_and_the_verifications() {
    let start = Instant::now();
    let mut burst = BurstReport::of(&[followed(start, 0, 12, 20)]);
    burst.peak = Some(Peak {
        pid: 7,
        hwm_kib: Some(2048),
        pss_peak_kib: Some(1024),
        threads_at_peak: [("tokio-runtime-w".to_owned(), 4)].into_iter().collect(),
        ..Peak::default()
    });
    let report = OriginReport {
        bursts: vec![burst],
        control_outage: Some(ControlOutageReport {
            down_ms: 5100.0,
            vmms_before: 4,
            vmms_down: 4,
            vmms_after: 4,
            remote_served: true,
            probes_ok: 4,
            ..ControlOutageReport::default()
        }),
        ..OriginReport::default()
    };
    let text = text(&report);
    assert!(text.contains("usable"), "{text}");
    assert!(
        text.contains("peak resident 2048 KiB, peak proportional 1024 KiB, 4 threads"),
        "{text}"
    );
    assert!(
        text.contains("control outage: down 5100 ms, VMMs 4 / 4 / 4, remote served true"),
        "{text}"
    );
}

#[test]
fn the_warm_stock_fails_its_burst_where_a_guest_was_lost_or_a_take_found_none() {
    let whole = WarmReport {
        stock: 16,
        built: 16,
        listed: 16,
        taken: 16,
        digests_checked: 16,
        ..WarmReport::default()
    };
    assert!(!whole.failed_any(16));
    let wider = WarmReport {
        stock: 32,
        built: 32,
        listed: 32,
        taken: 16,
        left: 16,
        ..WarmReport::default()
    };
    assert!(!wider.failed_any(16), "stock beyond the width stays idle");
    for (what, report) in [
        (
            "a build failed",
            WarmReport {
                build_failed: 1,
                ..whole.clone()
            },
        ),
        (
            "stock unlisted",
            WarmReport {
                listed: 15,
                ..whole.clone()
            },
        ),
        (
            "stock lost in the outage",
            WarmReport {
                outage_ms: Some(900.0),
                listed_after_outage: Some(12),
                ..whole.clone()
            },
        ),
        (
            "a take found none",
            WarmReport {
                taken: 15,
                no_warm: 1,
                ..whole.clone()
            },
        ),
        (
            "a fill mismatched",
            WarmReport {
                digest_mismatches: vec!["a holds 00, not 11".to_owned()],
                ..whole.clone()
            },
        ),
    ] {
        assert!(report.failed_any(16), "{what}");
        let burst = BurstReport {
            width: 16,
            ok: 16,
            warm: Some(report),
            ..BurstReport::default()
        };
        assert!(burst.failed_any(), "{what} fails the burst");
    }
    let mut report = OriginReport::default();
    report.bursts.push(BurstReport {
        width: 16,
        ok: 16,
        warm: Some(whole),
        ..BurstReport::default()
    });
    report.notes.push("warm".to_owned());
    assert!(!report.failed_any());
    assert!(
        text(&report).contains("warm stock: 16 asked, 16 built (0 failed)"),
        "{}",
        text(&report)
    );
}
