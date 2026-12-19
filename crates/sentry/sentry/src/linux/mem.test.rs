unsafe extern "C" {
    fn sentry_memcpy(dst: *mut u8, src: *const u8, n: usize) -> *mut u8;
    fn sentry_memmove(dst: *mut u8, src: *const u8, n: usize) -> *mut u8;
}

const GUARD: u8 = 0xA5;

fn pattern(len: usize, seed: usize) -> Vec<u8> {
    (0..len)
        .map(|i| (i.wrapping_mul(31).wrapping_add(seed) % 251) as u8)
        .collect()
}

#[test]
fn a_copy_moves_its_bytes_and_no_other() {
    let lengths = (0..=300).chain([511, 512, 513, 520, 1023, 1024, 1025, 4096, 4099]);
    for n in lengths {
        for src_align in 0..=8 {
            for dst_align in 0..=8 {
                let src_buf = {
                    let mut b = vec![0x5Au8; n + 32];
                    b[16 + src_align..16 + src_align + n].copy_from_slice(&pattern(n, n));
                    b
                };
                let mut dst_buf = vec![GUARD; n + 32];
                let dst = dst_buf[16 + dst_align..].as_mut_ptr();
                // SAFETY: both ranges lie inside their own buffers and do not overlap.
                let back = unsafe { sentry_memcpy(dst, src_buf[16 + src_align..].as_ptr(), n) };
                assert_eq!(back, dst, "n {n}");
                assert_eq!(
                    &dst_buf[16 + dst_align..16 + dst_align + n],
                    &src_buf[16 + src_align..16 + src_align + n],
                    "n {n} at {src_align}/{dst_align}"
                );
                assert!(
                    dst_buf[..16 + dst_align].iter().all(|&b| b == GUARD),
                    "n {n} before"
                );
                assert!(
                    dst_buf[16 + dst_align + n..].iter().all(|&b| b == GUARD),
                    "n {n} after"
                );
            }
        }
    }
}

#[test]
fn a_move_takes_ranges_that_overlap() {
    let lengths = (0..=200).chain(255..=4099);
    let distances: Vec<isize> = (-80..=80)
        .chain([200, -200, 513, -513, 127, 128, 129, 1024])
        .collect();
    for n in lengths {
        // Long lengths are many: a sample of them keeps the test quick.
        if n > 600 && n % 97 != 0 && ![1023, 1024, 1025, 1500, 4096, 4099].contains(&n) {
            continue;
        }
        for &d in &distances {
            let pad = 1100usize;
            let mut buf = pattern(n + 2 * pad, d.unsigned_abs());
            let mut want = buf.clone();
            let src = pad;
            let dst = (pad as isize + d) as usize;
            want.copy_within(src..src + n, dst);
            let base = buf.as_mut_ptr();
            // SAFETY: both ranges lie inside `buf`; a move takes ranges that overlap.
            let back = unsafe { sentry_memmove(base.add(dst), base.add(src), n) };
            assert_eq!(back, base.wrapping_add(dst), "n {n} d {d}");
            assert_eq!(buf, want, "n {n} d {d}");
        }
    }
}
