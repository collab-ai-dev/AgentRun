use super::*;

const LARGEST: u64 = 4 << 20;

fn want(of: u8, range: Range<u64>, place: usize) -> Want<u8> {
    Want {
        of,
        size: 64 << 20,
        range,
        place,
    }
}

fn joined(of: u8, range: Range<u64>, places: &[usize]) -> Joined<u8> {
    Joined {
        of,
        range,
        places: places.to_vec(),
    }
}

#[test]
fn what_touches_is_one_request_however_the_plan_orders_it() {
    let page = 4096;
    // Eight pages named in three jumps: 4 and 5, 0 and 1, 2 and 3; then 6 and 7.
    let wants = [(4, 0), (0, 1), (2, 2), (6, 3)]
        .map(|(first, place)| want(1, first * page..(first + 2) * page, place));
    let requests = join_wants(wants.clone(), LARGEST);
    assert_eq!(requests, [joined(1, 0..8 * page, &[0, 1, 2, 3])]);
    // Without the last one the chunk is asked for whole all the same.
    let requests = join_wants(wants[..3].to_vec(), LARGEST);
    assert_eq!(requests, [joined(1, 0..8 * page, &[0, 1, 2])]);
}

#[test]
fn a_gap_is_not_fetched_and_objects_are_not_mixed() {
    let requests = join_wants(
        [
            want(2, 9 * CHUNK..9 * CHUNK + 1, 0),
            want(1, 4 * CHUNK + 5..5 * CHUNK, 1),
            want(2, 0..CHUNK, 2),
            want(1, 5 * CHUNK..5 * CHUNK + 9, 3),
            want(1, 7 * CHUNK..7 * CHUNK, 4),
        ],
        LARGEST,
    );
    let expected = [
        joined(2, 9 * CHUNK..10 * CHUNK, &[0]),
        joined(1, 4 * CHUNK..6 * CHUNK, &[1, 3]),
        joined(2, 0..CHUNK, &[2]),
    ];
    assert_eq!(requests, expected);
}

#[test]
fn a_request_ends_with_its_object() {
    let short = Want {
        size: 3 * CHUNK + 100,
        ..want(1, 3 * CHUNK + 50..9 * CHUNK, 0)
    };
    let past = Want {
        size: CHUNK,
        ..want(2, CHUNK..2 * CHUNK, 1)
    };
    let requests = join_wants([short, past], LARGEST);
    assert_eq!(requests, [joined(1, 3 * CHUNK..3 * CHUNK + 100, &[0])]);
}

/// Requests cover what was wanted, once, in chunks and within the bound, and each names every want
/// it has bytes of: whoever waits for a want waits for all of them.
#[test]
fn every_want_is_in_the_requests_that_name_it() {
    // A small generator: the same wants each run.
    let mut seed = 0x9e37_79b9_u64;
    let mut draw = |most: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % most
    };
    for largest in [CHUNK, 5 * CHUNK, LARGEST] {
        for _ in 0..200 {
            let wants: Vec<Want<u8>> = (0..1 + draw(24))
                .map(|place| {
                    let start = draw(40 * CHUNK);
                    let length = 1 + draw(9 * CHUNK);
                    want(draw(2) as u8, start..start + length, place as usize)
                })
                .collect();
            let requests = join_wants(wants.clone(), largest);
            let mut chunks = std::collections::HashSet::new();
            for request in &requests {
                let range = &request.range;
                assert!(range.end - range.start <= largest && !range.is_empty());
                assert_eq!((range.start % CHUNK, range.end % CHUNK), (0, 0));
                for chunk in range.start / CHUNK..range.end / CHUNK {
                    assert!(chunks.insert((request.of, chunk)), "asked for twice");
                }
                let holds: Vec<usize> = (wants.iter())
                    .filter(|want| {
                        want.of == request.of
                            && want.range.start < range.end
                            && range.start < want.range.end
                    })
                    .map(|want| want.place)
                    .collect();
                assert_eq!(request.places, holds);
                assert!(!holds.is_empty());
            }
            let named: std::collections::HashSet<(u8, u64)> = (wants.iter())
                .flat_map(|want| {
                    let chunks = want.range.start / CHUNK..want.range.end.div_ceil(CHUNK);
                    chunks.map(|chunk| (want.of, chunk))
                })
                .collect();
            assert_eq!(chunks, named);
            assert!(requests.is_sorted_by_key(|request| request.places[0]));
        }
    }
}
