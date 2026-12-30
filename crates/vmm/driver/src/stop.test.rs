use super::*;

#[test]
fn the_resume_is_tried_three_times_and_no_more() {
    for (fails, answer) in [(0, Ok(1)), (1, Ok(2)), (2, Ok(3)), (3, Err(3)), (9, Err(3))] {
        let mut calls = 0;
        let got = resume_after_stop(|| {
            calls += 1;
            if calls > fails { Ok(()) } else { Err(calls) }
        });
        assert_eq!(got, answer, "{fails} failures");
        assert_eq!(calls, (fails + 1).min(RESUME_TRIES));
    }
}
