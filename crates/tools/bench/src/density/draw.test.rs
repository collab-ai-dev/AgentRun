use super::*;
use crate::density::mix::Mix;

#[test]
fn the_draws_are_those_of_the_table() {
    let mut first = Draws::of(0, 0);
    let numbers = [first.number(), first.number(), first.number()];
    assert_eq!(
        numbers,
        [
            0xe220_a839_7b1d_cdaf,
            0x6e78_9e6a_a1b9_65f4,
            0x06c4_5d18_8009_454f
        ]
    );
    let table = [
        (
            (0, 0),
            "21.482 look 0.268 search 1.124 install 1.910 search 2.820 install 5.050 look 7.422 look 12.318 look",
        ),
        (
            (0, 1),
            "8.360 look 35.406 search 5.875 search 20.984 look 3.362 search 5.178 python 6.069 look 5.726 search",
        ),
        (
            (5, 0),
            "12.438 python 10.824 look 2.145 look 7.900 python 12.775 data 3.283 walk 0.566 look 17.160 python",
        ),
        (
            (1, 250),
            "2.017 search 1.728 look 5.336 data 5.489 python 16.102 walk 6.686 python 0.967 look 50.000 look",
        ),
    ];
    let walks: Mix = "walks".parse().unwrap();
    for ((window, place), expected) in table {
        let mut draws = Draws::of(window, place);
        let drawn: Vec<String> = (0..8)
            .map(|_| {
                let pause = draws.pause(10.0);
                format!("{pause:.3} {}", walks.pick(draws.percent()).as_str())
            })
            .collect();
        assert_eq!(drawn.join(" "), expected, "window {window}, place {place}");
    }
}

#[test]
fn the_pauses_have_their_mean_and_their_bound() {
    let mut draws = Draws::of(3, 7);
    let pauses: Vec<f64> = (0..100_000).map(|_| draws.pause(10.0)).collect();
    let mean = pauses.iter().sum::<f64>() / pauses.len() as f64;
    // The cut at five means takes e^-5 of the mean away.
    assert!((mean - 9.93).abs() < 0.1, "{mean}");
    assert!(pauses.iter().all(|pause| (0.0..=50.0).contains(pause)));
}

#[test]
fn what_is_random_in_a_command_moves_no_pause() {
    let (mut pauses, mut again) = (Draws::of(2, 9), Draws::of(2, 9));
    let mut bodies = Draws::of_bodies(2, 9);
    let first = pauses.pause(10.0);
    assert_ne!(bodies.number(), Draws::of(2, 9).number());
    assert_eq!(first, again.pause(10.0));
    assert_ne!(
        Draws::of_bodies(0, 9).number(),
        Draws::of_starts(9).number()
    );
    assert_ne!(Draws::of_lives(9).number(), Draws::of_starts(9).number());
}
