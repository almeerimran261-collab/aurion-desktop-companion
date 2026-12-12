use contracts::{Intent, VisualizerView};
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
        ("GO TO GitHub.com", site("GitHub.com")),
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

#[test]
fn urls_keep_their_case() {
    assert_eq!(
        parse("go to youtube.com/watch?v=dQw4w9WgXcQ"),
        site("youtube.com/watch?v=dQw4w9WgXcQ")
    );
    assert_eq!(
        parse("open GitHub.com/Rust-Lang/Rust"),
        site("GitHub.com/Rust-Lang/Rust")
    );
}

#[test]
fn paths_keep_their_exact_spacing() {
    assert_eq!(
        parse("open file C:\\docs\\my  notes.txt"),
        file("C:\\docs\\my  notes.txt")
    );
    assert_eq!(parse("open folder\tD:\\work"), folder("D:\\work"));
    assert_eq!(
        parse("open   the   D:\\my  files   folder"),
        folder("D:\\my  files")
    );
}

#[test]
fn drive_phrases_open_the_drive_root() {
    let d = Intent::OpenFolder {
        path: r"D:\".into(),
    };
    for text in [
        "open D drive",
        "open the d drive",
        "open drive D",
        "open d:",
        "go to D drive",
        "Open D-drive.",
        "open the D drive folder",
        "open D:\\",
        "open the D: drive",
        "open \"D:\"",
        "open 'D:\\'",
        "open D:\\.",
    ] {
        assert_eq!(parse(text), d, "{text}");
    }
}

#[test]
fn a_bare_letter_is_not_a_drive() {
    assert_eq!(parse("open D"), app("d"));
    assert_eq!(parse("open D:\\work"), app("d:\\work"));
}

#[test]
fn explorer_phrases_open_the_file_explorer_app() {
    for text in [
        "open file explorer",
        "Open File Explorer.",
        "open   explorer",
        "open explorer!",
        "open file explorer?",
    ] {
        assert_eq!(parse(text), app("file explorer"), "{text}");
    }
    assert_eq!(parse("open file D:\\explorer"), file("D:\\explorer"));
    assert_eq!(
        parse("open file C:\\docs\\notes.txt"),
        file("C:\\docs\\notes.txt")
    );
}

#[test]
fn this_pc_phrases() {
    for text in ["open this pc", "open This PC.", "open my computer"] {
        assert_eq!(parse(text), Intent::OpenThisPc, "{text}");
    }
}

#[test]
fn other_words_are_not_drives() {
    for text in ["open google drive", "open onedrive", "open ab drive"] {
        assert!(!matches!(parse(text), Intent::OpenFolder { .. }), "{text}");
    }
}

fn visualizer(view: VisualizerView) -> Intent {
    Intent::ShowVisualizer { view }
}

#[test]
fn visualizer_phrases_choose_a_view() {
    let cases = [
        ("open visualizer", VisualizerView::Bubble),
        ("open the visualizer", VisualizerView::Bubble),
        ("Open The Visualizer.", VisualizerView::Bubble),
        ("open   visualizer!", VisualizerView::Bubble),
        ("show sorting", VisualizerView::Bubble),
        ("show me sorting?", VisualizerView::Bubble),
        ("SHOW ME SORTING", VisualizerView::Bubble),
        ("show bubble sort", VisualizerView::Bubble),
        ("show me bubble sort.", VisualizerView::Bubble),
        ("show selection sort", VisualizerView::Selection),
        ("Show me Selection Sort!", VisualizerView::Selection),
        ("show insertion sort", VisualizerView::Insertion),
        ("show me insertion sort", VisualizerView::Insertion),
        ("show linked list", VisualizerView::LinkedList),
        ("show me linked list", VisualizerView::LinkedList),
        ("show me a linked list.", VisualizerView::LinkedList),
        ("Show a Linked List", VisualizerView::LinkedList),
    ];
    for (text, view) in cases {
        assert_eq!(parse(text), visualizer(view), "{text}");
    }
}

#[test]
fn sentences_that_only_contain_visualizer_words_keep_their_meaning() {
    assert_eq!(parse("open sorting office"), app("sorting office"));
    assert_eq!(parse("open sorting"), app("sorting"));
    assert_eq!(parse("open visualizer pro"), app("visualizer pro"));
    for text in [
        "show me the linked list file",
        "show me sorting algorithms",
        "show bubble sort code",
        "please show sorting",
        "show me merge sort",
        "show",
    ] {
        assert!(matches!(parse(text), Intent::Unknown { .. }), "{text}");
    }
}

#[test]
fn messy_text_never_panics() {
    for input in [
        "İ open",
        "open İstanbul",
        "open \u{a0}notepad",
        "open\0notepad",
        "open folder \u{1F600}",
    ] {
        let _ = parse(input);
    }
}
