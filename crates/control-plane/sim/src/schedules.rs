//! Every order in which the steps of a few actors can happen. A drawn run needs luck to meet the
//! one order in a thousand that breaks a short protocol; a protocol of a dozen steps can be walked
//! through whole.

/// Calls `run` once for each merge of `streams` that keeps every actor's own order: stream `a` has
/// `streams[a]` steps, and `run` is handed the actors in the order in which they step. Answers how
/// many merges there were. `None` where there are more than `cap`, and `run` is not called: a walk
/// that grew too large says so instead of stopping half way.
pub fn every_order(streams: &[usize], cap: usize, mut run: impl FnMut(&[usize])) -> Option<usize> {
    let count = merges(streams).filter(|count| *count <= cap)?;
    let mut left = streams.to_vec();
    let mut order = Vec::with_capacity(streams.iter().sum());
    walk(&mut left, &mut order, &mut run);
    Some(count)
}

fn walk(left: &mut [usize], order: &mut Vec<usize>, run: &mut impl FnMut(&[usize])) {
    let mut is_over = true;
    for actor in 0..left.len() {
        if left[actor] == 0 {
            continue;
        }
        is_over = false;
        left[actor] -= 1;
        order.push(actor);
        walk(left, order, run);
        order.pop();
        left[actor] += 1;
    }
    if is_over {
        run(order);
    }
}

/// How many merges `streams` have: a product of binomials, each exact.
fn merges(streams: &[usize]) -> Option<usize> {
    let mut count = 1usize;
    let mut steps = 0usize;
    for stream in streams {
        for i in 1..=*stream {
            steps += 1;
            count = count.checked_mul(steps)? / i;
        }
    }
    Some(count)
}

#[cfg(test)]
#[path = "schedules.test.rs"]
mod tests;
