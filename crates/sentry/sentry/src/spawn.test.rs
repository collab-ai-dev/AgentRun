use super::*;

#[test]
fn a_thread_runs_its_work_and_answers_its_value() {
    let t = spawn(64 * 1024, || {
        let words = std::hint::black_box([7u64; 512]);
        words.iter().sum::<u64>()
    })
    .unwrap();
    assert_eq!(t.join().unwrap(), 7 * 512);
}
