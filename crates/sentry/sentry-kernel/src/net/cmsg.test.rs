use super::*;

fn rights(fds: &[i32]) -> Vec<u8> {
    let mut out = Vec::new();
    let d: Vec<u8> = fds.iter().flat_map(|f| f.to_le_bytes()).collect();
    push(&mut out, SOL_SOCKET, SCM_RIGHTS, &d);
    out
}

#[test]
fn a_sends_control_is_checked() {
    assert_eq!(parse_send(&[0; 4097]), Err(Errno::ENOBUFS));
    let mut c = rights(&[3, 4]);
    let mut creds = Vec::new();
    push(
        &mut creds,
        SOL_SOCKET,
        SCM_CREDENTIALS,
        &[1, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0],
    );
    c.extend_from_slice(&creds);
    push(&mut c, IPPROTO_IP, 2, &64i32.to_le_bytes());
    let p = parse_send(&c).unwrap();
    assert_eq!(p.rights, vec![3, 4]);
    assert_eq!(p.creds, Some((1, 2, 3)));
    assert_eq!(p.other, vec![(IPPROTO_IP, 2, 64i32.to_le_bytes().to_vec())]);
    // A length below 16, past the end, an unlisted message, short credentials.
    let mut bad = rights(&[3]);
    bad[0] = 15;
    assert_eq!(parse_send(&bad), Err(Errno::EINVAL));
    bad[0] = 200;
    assert_eq!(parse_send(&bad), Err(Errno::EINVAL));
    let mut odd = Vec::new();
    push(&mut odd, SOL_SOCKET, 3, &[0; 4]);
    assert_eq!(parse_send(&odd), Err(Errno::EINVAL));
    let mut short = Vec::new();
    push(&mut short, SOL_SOCKET, SCM_CREDENTIALS, &[0; 8]);
    assert_eq!(parse_send(&short), Err(Errno::EINVAL));
    // 253 descriptors in all, in two messages; 254 answers EINVAL.
    let mut two = rights(&(0..200).collect::<Vec<_>>());
    two.extend(rights(&(0..53).collect::<Vec<_>>()));
    assert_eq!(parse_send(&two).unwrap().rights.len(), 253);
    let mut over = rights(&(0..200).collect::<Vec<_>>());
    over.extend(rights(&(0..54).collect::<Vec<_>>()));
    assert_eq!(parse_send(&over), Err(Errno::EINVAL));
    // A tail shorter than a header ends the walk.
    let mut tail = rights(&[1]);
    tail.extend_from_slice(&[0; 8]);
    assert_eq!(parse_send(&tail).unwrap().rights, vec![1]);
}

#[test]
fn a_receive_is_built_and_cut_within_its_room() {
    let mut b = Builder::new(space(12) + 16 + 8);
    b.put(SOL_SOCKET, SCM_CREDENTIALS, &[7; 12]);
    assert_eq!(b.out.len(), 32);
    assert_eq!(b.rights_room(), 2);
    b.put_rights(&[5, 6], false);
    assert_eq!(b.out.len(), 56);
    assert_eq!(b.flags, 0);
    let r = parse_received(&b.out);
    assert_eq!(r.rights, vec![5, 6]);
    assert_eq!(r.creds, Some((0x0707_0707, 0x0707_0707, 0x0707_0707)));
    // A room below a header cuts the message out.
    let mut small = Builder::new(10);
    small.put(SOL_SOCKET, SCM_CREDENTIALS, &[0; 12]);
    assert!(small.out.is_empty());
    assert_eq!(small.flags, MSG_CTRUNC);
    // A room that holds part of the data cuts it.
    let mut part = Builder::new(20);
    part.put(SOL_SOCKET, SCM_CREDENTIALS, &[1; 12]);
    assert_eq!(part.out.len(), 20);
    assert_eq!(u64::from_le_bytes(part.out[..8].try_into().unwrap()), 20);
    assert_eq!(part.flags, MSG_CTRUNC);
    let mut cut = Builder::new(0);
    cut.put_rights(&[], true);
    assert_eq!(cut.flags, MSG_CTRUNC);
}
