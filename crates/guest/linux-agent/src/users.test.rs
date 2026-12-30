use agentrun_guest_wire::operations::{RunAsRoot, RunAsUser};

use super::*;

const PASSWD: &str = "\
root:x:0:0:root:/root:/bin/sh
# a comment
daemon:x:1:1:daemon:/usr/sbin:/usr/sbin/nologin
user:x:1000:1000::/home/user:/bin/bash
broken:x:notanumber:1::/:/bin/sh
";
const GROUP: &str = "\
root:x:0:
wheel:x:10:user,other
docker:x:999:user
user:x:1000:
";

#[test]
fn absent_or_root_is_uid_0() {
    for run_as in [None, Some(RunAs::Root(RunAsRoot {}))] {
        let identity = resolve(run_as.as_ref(), PASSWD, GROUP).unwrap();
        assert!(identity.is_root());
        assert_eq!(identity.home, "/root");
    }
    // An image that lists no root still has one.
    assert_eq!(Identity::root("").home, "/root");
}

#[test]
fn a_user_by_name_or_uid_takes_its_groups_and_home() {
    for name in ["user", "1000"] {
        let identity = resolve(
            Some(&RunAs::User(RunAsUser {
                name: name.to_string(),
            })),
            PASSWD,
            GROUP,
        )
        .unwrap();
        assert_eq!(
            identity,
            Identity {
                name: "user".to_string(),
                uid: 1000,
                gid: 1000,
                groups: vec![1000, 10, 999],
                home: "/home/user".to_string(),
            }
        );
    }
}

#[test]
fn a_user_the_image_does_not_list_is_refused() {
    for name in ["nobody", "4242", "broken"] {
        let error = resolve(
            Some(&RunAs::User(RunAsUser {
                name: name.to_string(),
            })),
            PASSWD,
            GROUP,
        )
        .unwrap_err();
        assert_eq!(
            error.code,
            agentrun_guest_wire::AgentErrorCode::InvalidRequest,
            "{name}"
        );
    }
}

#[test]
fn the_environment_is_the_agents_then_the_requests_then_the_users_home() {
    let identity = resolve(
        Some(&RunAs::User(RunAsUser {
            name: "user".to_string(),
        })),
        PASSWD,
        GROUP,
    )
    .unwrap();
    let agent = vec![
        ("PATH".to_string(), "/bin".to_string()),
        ("HOME".to_string(), "/".to_string()),
        ("TERM".to_string(), "linux".to_string()),
    ];
    let env = environment(
        agent.clone().into_iter(),
        &[
            ("TERM".to_string(), "xterm".to_string()),
            ("X".to_string(), "1".to_string()),
        ],
        &identity,
    );
    assert_eq!(
        env,
        vec![
            ("PATH".to_string(), "/bin".to_string()),
            ("HOME".to_string(), "/home/user".to_string()),
            ("TERM".to_string(), "xterm".to_string()),
            ("X".to_string(), "1".to_string()),
        ]
    );
    let named = environment(
        agent.into_iter(),
        &[("HOME".to_string(), "/elsewhere".to_string())],
        &identity,
    );
    assert!(named.contains(&("HOME".to_string(), "/elsewhere".to_string())));
    let bare = environment(std::iter::empty(), &[], &identity);
    assert_eq!(bare, vec![("HOME".to_string(), "/home/user".to_string())]);
}

#[test]
fn the_user_files_are_read_again_only_once_they_changed() {
    let dir = tempfile::tempdir().unwrap();
    let (passwd, group) = (dir.path().join("passwd"), dir.path().join("group"));
    let files = UserFiles::at(passwd.clone(), group);
    let (users, groups) = files.read();
    assert_eq!((&*users, &*groups), ("", ""), "a file that is not there");
    std::fs::write(&passwd, "root:x:0:0::/root:/bin/sh\n").unwrap();
    let (first, _) = files.read();
    assert!(first.starts_with("root"));
    let (second, _) = files.read();
    assert!(
        Arc::ptr_eq(&first, &second),
        "the same text, not read again"
    );
    // A tool that adds a user puts another file in its place.
    let next = dir.path().join("passwd-");
    std::fs::write(&next, "root:x:0:0::/home:/bin/sh\n").unwrap();
    std::fs::rename(&next, &passwd).unwrap();
    let (third, _) = files.read();
    assert!(third.contains("/home"));
}
