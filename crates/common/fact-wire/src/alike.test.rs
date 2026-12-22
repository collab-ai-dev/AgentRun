use super::*;

fn len<T: ?Sized + Eq + Hash>(alike: &Alike<T>) -> usize {
    alike.0.read().unwrap().values.len()
}

#[test]
fn equal_values_share_one_copy() {
    let texts: Alike<str> = Alike::new();
    let first = texts.share("aaaaaaaa/base@1");
    let second = texts.share(String::from("aaaaaaaa/base@1").as_str());
    assert!(Arc::ptr_eq(&first, &second));
    assert!(!Arc::ptr_eq(&first, &texts.share("aaaaaaaa/base@2")));
}

#[test]
fn what_nothing_uses_any_more_goes_when_the_table_doubled() {
    let texts: Alike<str> = Alike::new();
    let used: Vec<Arc<str>> = (0..600)
        .map(|n| texts.share(format!("used-{n}").as_str()))
        .collect();
    for n in 0..424 {
        texts.share(format!("gone-{n}").as_str());
    }
    assert_eq!(len(&texts), 1_024);
    let one_more = texts.share("one-more");
    assert_eq!(len(&texts), 601);
    // None in use was lost, and the next look comes when the table doubled again.
    for (n, kept) in used.iter().enumerate() {
        assert!(Arc::ptr_eq(
            kept,
            &texts.share(format!("used-{n}").as_str())
        ));
    }
    for n in 0..599 {
        texts.share(format!("more-{n}").as_str());
    }
    assert_eq!(len(&texts), 1_200);
    texts.share("over");
    assert_eq!(len(&texts), 602);
    assert_eq!(&*one_more, "one-more");
}

#[test]
fn threads_that_share_at_once_agree_on_one_copy() {
    let texts: Arc<Alike<str>> = Arc::new(Alike::new());
    let threads: Vec<_> = (0..8)
        .map(|_| {
            let texts = Arc::clone(&texts);
            std::thread::spawn(move || {
                (0..3_000)
                    .map(|n| texts.share(format!("name-{}", n % 1_500).as_str()))
                    .collect::<Vec<_>>()
            })
        })
        .collect();
    let shared: Vec<Vec<Arc<str>>> = threads
        .into_iter()
        .map(|thread| thread.join().unwrap())
        .collect();
    for names in &shared {
        for (name, first) in names.iter().zip(&shared[0]) {
            assert!(Arc::ptr_eq(name, first));
        }
    }
}
