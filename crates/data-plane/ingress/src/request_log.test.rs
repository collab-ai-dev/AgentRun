use super::*;

fn turns(window: &mut Window, now: Instant, count: usize) -> Vec<Turn> {
    (0..count).map(|_| window.turn(now)).collect()
}

#[tokio::test(start_paused = true)]
async fn a_window_writes_ten_lines_and_holds_the_others_back() {
    let start = Instant::now();
    let mut window = Window::default();
    let first = turns(&mut window, start, 1_000);
    assert!(first[..10].iter().all(|turn| *turn == Turn::Write));
    assert_eq!(first[10], Turn::HoldBackFirst(start + WINDOW));
    assert!(first[11..].iter().all(|turn| *turn == Turn::HoldBack));
    assert_eq!(window.held_back, 990);
    // Its task has not taken the count yet: the late one is in it.
    assert_eq!(window.turn(start + WINDOW), Turn::HoldBack);
    window = Window::default();
    assert_eq!(window.turn(start + WINDOW), Turn::Write);
}

#[tokio::test(start_paused = true)]
async fn a_window_that_held_nothing_back_ends_by_itself() {
    let start = Instant::now();
    let mut window = Window::default();
    assert!(
        turns(&mut window, start, 10)
            .iter()
            .all(|t| *t == Turn::Write)
    );
    let next = turns(&mut window, start + WINDOW, 11);
    assert!(next[..10].iter().all(|turn| *turn == Turn::Write));
    assert_eq!(next[10], Turn::HoldBackFirst(start + WINDOW + WINDOW));
}
