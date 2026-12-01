use super::*;

#[test]
fn labels_resolve_forward_and_a_far_jump_is_refused() {
    let mut b = Builder::new();
    let end = b.label();
    b.load(OFF_NR);
    b.jump(JEQ, 1, To::Label(end), To::Next);
    b.ret(KILL_PROCESS);
    b.place(end);
    b.ret(ALLOW);
    let p = b.build().unwrap();
    assert_eq!(p[1].jt, 1);
    assert_eq!(run(&p, &Data::call(1, 0, [0; 6])).unwrap().verdict, ALLOW);
    assert_eq!(
        run(&p, &Data::call(2, 0, [0; 6])).unwrap().verdict,
        KILL_PROCESS
    );

    let mut b = Builder::new();
    let far = b.label();
    b.jump(JEQ, 0, To::Label(far), To::Next);
    for _ in 0..256 {
        b.ret(ALLOW);
    }
    b.place(far);
    b.ret(ALLOW);
    assert_eq!(
        b.build(),
        Err(TooFar {
            at: 0,
            distance: 256
        })
    );
}

#[test]
fn an_unplaced_label_is_refused() {
    let mut b = Builder::new();
    let l = b.label();
    b.ja(l);
    assert!(b.build().is_err());
}

#[test]
fn the_interpreter_reads_each_word_of_seccomp_data() {
    let d = Data::call(
        7,
        0x1234_5678_9abc_def0,
        [0x1_0000_0002, 0, 0, 0, 0, 0xffff_0000_0000_0001],
    );
    let program = |offset| {
        let mut b = Builder::new();
        b.load(offset);
        b.jump(JEQ, 0, To::Next, To::Next);
        b.ret(0);
        b.build().unwrap()
    };
    let acc = |offset: u32| d.word(offset).unwrap();
    assert_eq!(acc(OFF_NR), 7);
    assert_eq!(acc(OFF_ARCH), ARCH_X86_64);
    assert_eq!(acc(OFF_IP_LO), 0x9abc_def0);
    assert_eq!(acc(OFF_IP_HI), 0x1234_5678);
    assert_eq!(acc(off_arg(0)), 2);
    assert_eq!(acc(off_arg(0) + 4), 1);
    assert_eq!(acc(off_arg(5)), 1);
    assert_eq!(acc(off_arg(5) + 4), 0xffff_0000);
    assert!(run(&program(64), &d).is_none());
    assert!(run(&program(OFF_NR), &d).is_some());
}

#[test]
fn an_entry_is_eight_native_bytes() {
    let i = Insn {
        code: JEQ,
        jt: 3,
        jf: 4,
        k: 0x0102_0304,
    };
    let b = i.to_bytes();
    assert_eq!(&b[..2], &JEQ.to_ne_bytes());
    assert_eq!((b[2], b[3]), (3, 4));
    assert_eq!(&b[4..], &0x0102_0304u32.to_ne_bytes());
    assert_eq!(to_bytes(&[i, i]).len(), 16);
}
