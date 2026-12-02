use contracts::Intent;
use router::parse;

fn app(name: &str) -> Intent {
    Intent::OpenApp { name: name.into() }
}
fn folder(path: &str) -> Intent {
    Intent::OpenFolder { path: path.into() }
}
fn file(path: &str) -> Intent {
    Intent::OpenFile { path: path.into() }
}
fn site(target: &str) -> Intent {
    Intent::OpenSite {
        target: target.into(),
    }
}

#[test]
fn parses_supported_phrasings() {
    let cases: Vec<(&str, Intent)> = vec![
        ("open notepad", app("notepad")),
        ("  OPEN   Notepad ", app("notepad")),
        ("launch calculator", app("calculator")),
        ("start chrome", app("chrome")),
        ("open visual studio code", app("visual studio code")),
        ("open github", app("github")),
        ("open folder D:\\work", folder("D:\\work")),
        ("Open Folder \"D:\\my files\"", folder("D:\\my files")),
        ("open the D:\\work folder", folder("D:\\work")),
        ("open file C:\\docs\\notes.txt", file("C:\\docs\\notes.txt")),
        (
            "open file 'C:\\docs\\my notes.txt'",
            file("C:\\docs\\my notes.txt"),
        ),
        ("go to youtube", site("youtube")),
        ("GO TO GitHub.com", site("github.com")),
        ("open github.com", site("github.com")),
        ("cancel", Intent::Cancel),
        ("STOP", Intent::Cancel),
        ("never mind", Intent::Cancel),
    ];
    assert!(cases.len() >= 15);
    for (input, expected) in cases {
        assert_eq!(parse(input), expected, "input: {input:?}");
    }
}

#[test]
fn unsupported_input_is_unknown() {
    let long = "x".repeat(10_000);
    for input in [
        "",
        "   ",
        "what's the weather",
        "open",
        "open folder",
        long.as_str(),
        "打开记事本",
    ] {
        match parse(input) {
            Intent::Unknown { raw } => {
                assert!(raw.chars().count() <= 200, "raw too long for {input:?}");
                assert_eq!(raw, input.trim().chars().take(200).collect::<String>());
            }
            other => panic!("expected Unknown for {input:?}, got {other:?}"),
        }
    }
}
