use super::*;
use crate::chain::tests::chain;

fn regions(pages: u64) -> Regions {
    let body = format!(
        r#"[{{"base_host_virt_addr":1048576,"size":{},"offset":0}}]"#,
        pages * 4096
    );
    Regions::parse(body.as_bytes(), pages * 4096).unwrap()
}

#[test]
fn a_span_follows_one_source() {
    let base: Vec<(u64, bool)> = (0..256).map(|p| (p, (100..110).contains(&p))).collect();
    let c = chain(256, &[&base, &[(50, false), (51, false)]]);
    let (removed, served, r) = (PageSet::new(256), PageSet::new(256), regions(256));
    let s = plan_span(&c, &removed, &served, &r, 0, 64).unwrap();
    assert_eq!(
        s,
        Span {
            first: 0,
            pages: 50,
            source: SpanSource::Data {
                generation: 0,
                data_page: 0
            }
        }
    );
    let s = plan_span(&c, &removed, &served, &r, 50, 64).unwrap();
    assert_eq!(s.pages, 2);
    assert_eq!(
        s.source,
        SpanSource::Data {
            generation: 1,
            data_page: 0
        }
    );
    let s = plan_span(&c, &removed, &served, &r, 100, 64).unwrap();
    assert_eq!((s.pages, s.source), (10, SpanSource::Zero));
    assert!(s.source.is_zero());
    // The span setting bounds it.
    assert_eq!(
        plan_span(&c, &removed, &served, &r, 120, 64).unwrap().pages,
        64
    );
    assert_eq!(
        plan_span(&c, &removed, &served, &r, 250, 64).unwrap().pages,
        6
    );
    assert!(plan_span(&c, &removed, &served, &r, 256, 64).is_none());
}

#[test]
fn a_span_stops_before_served_and_removed_pages() {
    let base: Vec<(u64, bool)> = (0..256).map(|p| (p, false)).collect();
    let c = chain(256, &[&base]);
    let (removed, served, r) = (PageSet::new(256), PageSet::new(256), regions(256));
    served.insert(10..11);
    removed.insert(20..23);
    assert_eq!(
        plan_span(&c, &removed, &served, &r, 0, 64).unwrap().pages,
        10
    );
    assert_eq!(
        plan_span(&c, &removed, &served, &r, 11, 64).unwrap().pages,
        9
    );
    let s = plan_span(&c, &removed, &served, &r, 20, 64).unwrap();
    assert_eq!((s.pages, s.source), (3, SpanSource::Removed));
}

#[test]
fn a_span_keeps_inside_its_slot() {
    assert_eq!(span_pages(0), 64);
    assert_eq!(span_pages(16), 16);
    let pages = SLOT_PAGES + 64;
    let base: Vec<(u64, bool)> = vec![(0, false)];
    let mut c_base = base;
    c_base.extend((1..pages).map(|p| (p, false)));
    let c = chain(pages, &[&c_base]);
    let (removed, served, r) = (PageSet::new(pages), PageSet::new(pages), regions(pages));
    let s = plan_span(&c, &removed, &served, &r, SLOT_PAGES - 10, 64).unwrap();
    assert_eq!(s.pages, 10);
}
