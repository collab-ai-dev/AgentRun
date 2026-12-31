use super::{Commands, System};

fn system(commands: Commands, directory: &str) -> System {
    System {
        commands,
        directory: directory.to_string(),
    }
}

#[test]
fn each_system_names_its_own_programs_and_paths() {
    let unix = system(Commands::Unix, "/tmp");
    assert_eq!(unix.path("a"), "/tmp/a");
    assert_eq!(unix.succeed(), ["/bin/sh", "-c", "exit 0"]);
    assert_eq!(unix.remove("/tmp/a"), ["/bin/rm", "-f", "/tmp/a"]);
    let windows = system(Commands::Windows, r"C:\Windows\Temp");
    assert_eq!(windows.path("a"), r"C:\Windows\Temp\a");
    assert_eq!(
        windows.remove(r"C:\a"),
        [
            r"C:\Windows\System32\cmd.exe",
            "/d",
            "/c",
            "del",
            "/q",
            r"C:\a"
        ]
    );
    assert_eq!(
        windows.output("o", "e", 7)[4],
        "[Console]::Out.Write('o');[Console]::Error.Write('e');exit 7"
    );
}
