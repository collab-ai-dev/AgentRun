use super::*;

/// The sentry's interpreter of a tenant filter, as far as the compiler's output needs it.
fn run(program: &[u8], nr: u32, arch: u32, args: [u64; 6]) -> (u32, usize) {
    let code: Vec<Instruction> = program
        .chunks_exact(8)
        .map(|c| Instruction::from_bytes(c.try_into().unwrap()))
        .collect();
    let mut data = [0u8; 64];
    data[..4].copy_from_slice(&nr.to_le_bytes());
    data[4..8].copy_from_slice(&arch.to_le_bytes());
    for (i, a) in args.iter().enumerate() {
        data[16 + 8 * i..24 + 8 * i].copy_from_slice(&a.to_le_bytes());
    }
    let mut a: u32 = 0;
    let mut pc = 0usize;
    let mut steps = 0;
    loop {
        let i = code[pc];
        steps += 1;
        pc += 1;
        match i.code {
            LD_ABS => {
                let k = i.k as usize;
                a = u32::from_le_bytes(data[k..k + 4].try_into().unwrap());
            }
            AND => a &= i.k,
            RET => return (i.k, steps),
            JA => pc += i.k as usize,
            JEQ | JGT | JGE => {
                let hit = match i.code {
                    JEQ => a == i.k,
                    JGT => a > i.k,
                    _ => a >= i.k,
                };
                pc += usize::from(if hit { i.jt } else { i.jf });
            }
            other => panic!("unknown code {other:#x}"),
        }
        assert!(pc < code.len(), "ran off the end");
    }
}

fn profile(json: &str) -> Seccomp {
    serde_json::from_str(json).unwrap()
}

const ERRNO_1: u32 = RET_ERRNO | 1;

#[test]
fn named_calls_are_found_and_unlisted_calls_take_the_default() {
    let p = profile(
        r#"{"defaultAction":"SCMP_ACT_ERRNO","syscalls":[
            {"names":["read","write","mkdir","_llseek"],"action":"SCMP_ACT_ALLOW"},
            {"names":["kill"],"action":"SCMP_ACT_KILL_PROCESS"}]}"#,
    );
    let f = compile(&p).unwrap();
    assert!(f.is_whole());
    assert!(!f.log);
    let arch = AUDIT_ARCH_X86_64;
    assert_eq!(run(&f.program, 0, arch, [0; 6]).0, RET_ALLOW);
    assert_eq!(run(&f.program, 1, arch, [0; 6]).0, RET_ALLOW);
    assert_eq!(run(&f.program, 83, arch, [0; 6]).0, RET_ALLOW);
    assert_eq!(run(&f.program, 62, arch, [0; 6]).0, RET_KILL_PROCESS);
    assert_eq!(run(&f.program, 2, arch, [0; 6]).0, ERRNO_1);
    assert_eq!(run(&f.program, 469, arch, [0; 6]).0, ERRNO_1);
}

#[test]
fn x32_numbers_and_other_architectures_are_killed() {
    let p = profile(r#"{"defaultAction":"SCMP_ACT_ALLOW"}"#);
    let f = compile(&p).unwrap();
    assert_eq!(
        run(&f.program, 0x4000_0000, AUDIT_ARCH_X86_64, [0; 6]).0,
        RET_KILL_PROCESS
    );
    assert_eq!(
        run(&f.program, 0x4000_0001, AUDIT_ARCH_X86_64, [0; 6]).0,
        RET_KILL_PROCESS
    );
    assert_eq!(run(&f.program, 0, 0x4000_0003, [0; 6]).0, RET_KILL_PROCESS);
    assert_eq!(
        run(&f.program, 0x3fff_ffff, AUDIT_ARCH_X86_64, [0; 6]).0,
        RET_ALLOW
    );
}

#[test]
fn an_errno_mkdir_profile_answers_eperm() {
    let p = profile(
        r#"{"defaultAction":"SCMP_ACT_ALLOW","syscalls":[
            {"names":["mkdir","mkdirat"],"action":"SCMP_ACT_ERRNO","errnoRet":1}]}"#,
    );
    let f = compile(&p).unwrap();
    assert_eq!(
        run(&f.program, 83, AUDIT_ARCH_X86_64, [0; 6]).0,
        RET_ERRNO | 1
    );
    assert_eq!(
        run(&f.program, 258, AUDIT_ARCH_X86_64, [0; 6]).0,
        RET_ERRNO | 1
    );
    assert_eq!(run(&f.program, 84, AUDIT_ARCH_X86_64, [0; 6]).0, RET_ALLOW);
}

#[test]
fn an_all_call_profile_stays_under_1200_instructions() {
    let names: Vec<String> = syscalls::CALLS
        .iter()
        .map(|(n, _)| format!("\"{n}\""))
        .collect();
    let json = format!(
        r#"{{"defaultAction":"SCMP_ACT_ERRNO","defaultErrnoRet":38,"syscalls":[{{"names":[{}],"action":"SCMP_ACT_ALLOW"}}]}}"#,
        names.join(",")
    );
    let f = compile(&profile(&json)).unwrap();
    let count = f.program.len() / 8;
    assert!(count < 1200, "{count}");
    for (_, nr) in syscalls::CALLS {
        assert_eq!(
            run(&f.program, nr, AUDIT_ARCH_X86_64, [0; 6]).0,
            RET_ALLOW,
            "{nr}"
        );
    }
    for nr in [337, 400, 423, 470, 1000] {
        assert_eq!(
            run(&f.program, nr, AUDIT_ARCH_X86_64, [0; 6]).0,
            RET_ERRNO | 38
        );
    }
}

#[test]
fn dockers_clone_mask_rule_and_rule_order() {
    // Allow clone without namespace flags; refuse it with any.
    let p = profile(
        r#"{"defaultAction":"SCMP_ACT_ERRNO","syscalls":[
            {"names":["clone"],"action":"SCMP_ACT_ALLOW",
             "args":[{"index":0,"value":2114060288,"valueTwo":0,"op":"SCMP_CMP_MASKED_EQ"}]},
            {"names":["personality"],"action":"SCMP_ACT_ALLOW","args":[{"index":0,"value":0,"op":"SCMP_CMP_EQ"}]},
            {"names":["personality"],"action":"SCMP_ACT_ALLOW","args":[{"index":0,"value":8,"op":"SCMP_CMP_EQ"}]},
            {"names":["personality"],"action":"SCMP_ACT_KILL"},
            {"names":["personality"],"action":"SCMP_ACT_ALLOW"}]}"#,
    );
    let f = compile(&p).unwrap();
    let arch = AUDIT_ARCH_X86_64;
    let clone_thread = 0x0001_0000 | 0x0000_0100;
    assert_eq!(
        run(&f.program, 56, arch, [clone_thread, 0, 0, 0, 0, 0]).0,
        RET_ALLOW
    );
    let clone_newns = 0x0002_0000;
    assert_eq!(
        run(&f.program, 56, arch, [clone_newns, 0, 0, 0, 0, 0]).0,
        ERRNO_1
    );
    // A high word outside the mask passes, as the mask has none there.
    assert_eq!(
        run(&f.program, 56, arch, [1 << 40, 0, 0, 0, 0, 0]).0,
        RET_ALLOW
    );
    assert_eq!(run(&f.program, 135, arch, [0; 6]).0, RET_ALLOW);
    assert_eq!(run(&f.program, 135, arch, [8, 0, 0, 0, 0, 0]).0, RET_ALLOW);
    // The unconditional KILL stops the rules: the later ALLOW is never reached.
    assert_eq!(
        run(&f.program, 135, arch, [9, 0, 0, 0, 0, 0]).0,
        RET_KILL_THREAD
    );
    // A 64-bit EQ checks the high word too.
    assert_eq!(
        run(&f.program, 135, arch, [1 << 32, 0, 0, 0, 0, 0]).0,
        RET_KILL_THREAD
    );
}

#[test]
fn every_comparison_holds_at_its_edges() {
    let values: [u64; 3] = [5, 0x1_0000_0005, u64::MAX - 1];
    for (op, holds) in [
        (
            "SCMP_CMP_EQ",
            (|a: u64, v: u64| a == v) as fn(u64, u64) -> bool,
        ),
        ("SCMP_CMP_NE", |a, v| a != v),
        ("SCMP_CMP_LT", |a, v| a < v),
        ("SCMP_CMP_LE", |a, v| a <= v),
        ("SCMP_CMP_GT", |a, v| a > v),
        ("SCMP_CMP_GE", |a, v| a >= v),
    ] {
        for v in values {
            let json = format!(
                r#"{{"defaultAction":"SCMP_ACT_ERRNO","syscalls":[{{"names":["read"],"action":"SCMP_ACT_ALLOW","args":[{{"index":3,"value":{v},"op":"{op}"}}]}}]}}"#
            );
            let f = compile(&profile(&json)).unwrap();
            let probes = [
                0,
                v.wrapping_sub(1),
                v,
                v.wrapping_add(1),
                v ^ (1 << 32),
                v.wrapping_add(1 << 32),
                v.wrapping_sub(1 << 32),
                u64::MAX,
            ];
            for a in probes {
                let got = run(&f.program, 0, AUDIT_ARCH_X86_64, [0, 0, 0, a, 0, 0]).0;
                let want = if holds(a, v) { RET_ALLOW } else { ERRNO_1 };
                assert_eq!(got, want, "{op} arg {a:#x} value {v:#x}");
            }
        }
    }
}

#[test]
fn masked_eq_covers_both_words() {
    let json = r#"{"defaultAction":"SCMP_ACT_ERRNO","syscalls":[{"names":["ioctl"],"action":"SCMP_ACT_ALLOW",
        "args":[{"index":5,"value":18446744069414584575,"valueTwo":4294967296,"op":"SCMP_CMP_MASKED_EQ"}]}]}"#;
    // mask 0xffff_ffff_0000_00ff, expected 0x0000_0001_0000_0000
    let f = compile(&profile(json)).unwrap();
    let arch = AUDIT_ARCH_X86_64;
    assert_eq!(
        run(&f.program, 16, arch, [0, 0, 0, 0, 0, 0x1_0000_ff00]).0,
        RET_ALLOW
    );
    assert_eq!(
        run(&f.program, 16, arch, [0, 0, 0, 0, 0, 0x1_0000_0001]).0,
        ERRNO_1
    );
    assert_eq!(
        run(&f.program, 16, arch, [0, 0, 0, 0, 0, 0x2_0000_0000]).0,
        ERRNO_1
    );
}

#[test]
fn actions_and_the_log_flag() {
    let p = profile(
        r#"{"defaultAction":"SCMP_ACT_TRACE","defaultErrnoRet":7,"flags":["SECCOMP_FILTER_FLAG_LOG","SECCOMP_FILTER_FLAG_TSYNC","SECCOMP_FILTER_FLAG_SPEC_ALLOW"],
            "syscalls":[{"names":["read"],"action":"SCMP_ACT_TRAP"},{"names":["write"],"action":"SCMP_ACT_LOG"},
                        {"names":["close"],"action":"SCMP_ACT_KILL_THREAD"},{"names":["open"],"action":"SCMP_ACT_ERRNO","errnoRet":13}]}"#,
    );
    let f = compile(&p).unwrap();
    assert!(f.log);
    let arch = AUDIT_ARCH_X86_64;
    assert_eq!(run(&f.program, 0, arch, [0; 6]).0, RET_TRAP);
    assert_eq!(run(&f.program, 1, arch, [0; 6]).0, RET_LOG);
    assert_eq!(run(&f.program, 3, arch, [0; 6]).0, RET_KILL_THREAD);
    assert_eq!(run(&f.program, 2, arch, [0; 6]).0, RET_ERRNO | 13);
    assert_eq!(run(&f.program, 4, arch, [0; 6]).0, RET_TRACE | 7);
}

#[test]
fn a_rule_equal_to_the_default_adds_nothing() {
    let none = compile(&profile(r#"{"defaultAction":"SCMP_ACT_ALLOW"}"#)).unwrap();
    let same = compile(&profile(
        r#"{"defaultAction":"SCMP_ACT_ALLOW","syscalls":[{"names":["read","write"],"action":"SCMP_ACT_ALLOW"}]}"#,
    ))
    .unwrap();
    assert_eq!(none.program, same.program);
}

#[test]
fn the_refusals_name_what_they_refuse() {
    let cases = [
        (
            r#"{"defaultAction":"SCMP_ACT_ALLOW","listenerPath":"/run/x"}"#,
            "listenerPath",
        ),
        (
            r#"{"defaultAction":"SCMP_ACT_ALLOW","listenerMetadata":"m"}"#,
            "listenerMetadata",
        ),
        (
            r#"{"defaultAction":"SCMP_ACT_ALLOW","architectures":["SCMP_ARCH_AARCH64"]}"#,
            "architectures",
        ),
        (
            r#"{"defaultAction":"SCMP_ACT_ALLOW","flags":["SECCOMP_FILTER_FLAG_NEW_LISTENER"]}"#,
            "flags",
        ),
        (r#"{"defaultAction":"SCMP_ACT_NOTIFY"}"#, "SCMP_ACT_NOTIFY"),
        (r#"{"defaultAction":"SCMP_ACT_WHAT"}"#, "SCMP_ACT_WHAT"),
        (
            r#"{"defaultAction":"SCMP_ACT_ALLOW","syscalls":[{"names":["read"],"action":"SCMP_ACT_ERRNO","args":[{"index":6,"value":0,"op":"SCMP_CMP_EQ"}]}]}"#,
            "index 6",
        ),
        (
            r#"{"defaultAction":"SCMP_ACT_ALLOW","syscalls":[{"names":["read"],"action":"SCMP_ACT_ERRNO","args":[{"index":0,"value":0,"op":"SCMP_CMP_XX"}]}]}"#,
            "SCMP_CMP_XX",
        ),
    ];
    for (json, name) in cases {
        let err = compile(&profile(json)).unwrap_err();
        assert!(err.to_string().contains(name), "{err}");
    }
    compile(&profile(
        r#"{"defaultAction":"SCMP_ACT_ALLOW","architectures":["SCMP_ARCH_X86_64","SCMP_ARCH_X86","SCMP_ARCH_X32"]}"#,
    ))
    .unwrap();
}

#[test]
fn instructions_round_trip_their_bytes() {
    let i = Instruction {
        code: JEQ,
        jt: 3,
        jf: 7,
        k: 0xdead_beef,
    };
    assert_eq!(i.bytes(), [0x15, 0, 3, 7, 0xef, 0xbe, 0xad, 0xde]);
    assert_eq!(Instruction::from_bytes(i.bytes()), i);
}
