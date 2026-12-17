use super::*;

fn idle_on(cpu: u32) -> Arc<Idle> {
    let i = Arc::new(Idle::default());
    i.cpu.store(cpu, Ordering::Relaxed);
    i
}

#[test]
fn a_job_goes_to_a_thread_of_the_givers_cpu_then_to_the_warmest() {
    let list: Vec<Arc<Idle>> = [7, 3, 7, 5].into_iter().map(idle_on).collect();
    let at = |l: &[Arc<Idle>], x: &Arc<Idle>| l.iter().position(|i| Arc::ptr_eq(i, x));
    // The last thread of the giver's CPU.
    let mut l = list.clone();
    let got = pick(&mut l, Some(7)).unwrap();
    assert_eq!(at(&list, &got), Some(2));
    assert_eq!(l.len(), 3);
    let got = pick(&mut l, Some(7)).unwrap();
    assert_eq!(at(&list, &got), Some(0));
    // No thread of the giver's CPU: the last of all.
    let mut l = list.clone();
    let got = pick(&mut l, Some(9)).unwrap();
    assert_eq!(at(&list, &got), Some(3));
    // The giver's CPU unknown: the last of all.
    let mut l = list.clone();
    let got = pick(&mut l, None).unwrap();
    assert_eq!(at(&list, &got), Some(3));
    // A fresh thread records no CPU and matches none.
    let fresh = Arc::new(Idle::default());
    assert_eq!(fresh.cpu.load(Ordering::Relaxed), NO_CPU);
    let mut l = vec![Arc::clone(&fresh), idle_on(3)];
    let got = pick(&mut l, Some(NO_CPU - 1)).unwrap();
    assert_eq!(got.cpu.load(Ordering::Relaxed), 3);
    // An empty list gives none.
    assert!(pick(&mut Vec::new(), Some(3)).is_none());
}
