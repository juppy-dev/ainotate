use std::path::PathBuf;

use ainotate::{
    cli::{Cli, Command, normalize_url},
    geom::Rect,
    paths::Paths,
};
use clap::Parser;

#[test]
fn no_subcommand_runs_app() {
    assert_eq!(
        Cli::try_parse_from(["ainotate"]).unwrap().command(),
        Command::App
    );
}

#[test]
fn review_takes_url_and_optional_project() {
    let cli =
        Cli::try_parse_from(["ainotate", "review", "localhost:4321", "--project", "/r"]).unwrap();
    assert_eq!(
        cli.command(),
        Command::Review {
            url: "localhost:4321".into(),
            project: Some(PathBuf::from("/r")),
        }
    );
    let cli = Cli::try_parse_from(["ainotate", "review", "example.com"]).unwrap();
    assert_eq!(
        cli.command(),
        Command::Review {
            url: "example.com".into(),
            project: None
        }
    );
}

#[test]
fn mcp_and_setup_subcommands_parse() {
    for (arg, command) in [
        ("mcp", Command::Mcp),
        ("install", Command::Install),
        ("uninstall", Command::Uninstall),
    ] {
        assert_eq!(
            Cli::try_parse_from(["ainotate", arg]).unwrap().command(),
            command
        );
    }
}

#[test]
fn normalize_url_adds_scheme_only_when_missing() {
    assert_eq!(normalize_url("localhost:4321"), "http://localhost:4321");
    assert_eq!(
        normalize_url("https://example.com/a"),
        "https://example.com/a"
    );
    assert_eq!(
        normalize_url("http://localhost:8080/a"),
        "http://localhost:8080/a"
    );
    assert_eq!(normalize_url("[::1]:4321"), "http://[::1]:4321");
    assert_eq!(
        normalize_url("example.com/?next=https://other.example/"),
        "http://example.com/?next=https://other.example/"
    );
}

#[test]
fn paths_derive_from_home() {
    let p = Paths::new(PathBuf::from("/tmp/ai"));
    assert_eq!(p.home, PathBuf::from("/tmp/ai"));
    assert_eq!(p.socket, PathBuf::from("/tmp/ai/ainotate.sock"));
    assert_eq!(p.chrome_profile, PathBuf::from("/tmp/ai/chrome-profile"));
    assert_eq!(p.inbox, PathBuf::from("/tmp/ai/inbox"));
}

#[test]
fn rect_contains_and_intersects() {
    let r = Rect {
        x: 10.0,
        y: 10.0,
        width: 100.0,
        height: 50.0,
    };
    assert!(r.contains((10.0, 10.0)));
    assert!(!r.contains((110.0, 30.0)));
    assert!(!r.contains((20.0, 60.0)));
    assert!(r.intersects(&Rect {
        x: 100.0,
        y: 50.0,
        width: 20.0,
        height: 20.0
    }));
    assert!(!r.intersects(&Rect { x: 110.0, ..r }));
    assert!(!r.intersects(&Rect {
        x: 50.0,
        width: 0.0,
        ..r
    }));
}

#[test]
fn rect_compares_all_coordinates_with_tolerance() {
    let r = Rect {
        x: -10.0,
        y: 5.0,
        width: 20.0,
        height: 10.0,
    };
    assert!(r.approx_eq(
        &Rect {
            x: -9.5,
            height: 9.5,
            ..r
        },
        0.5
    ));
    assert!(!r.approx_eq(&Rect { width: 21.0, ..r }, 0.5));
    let json = serde_json::to_string(&r).unwrap();
    assert_eq!(serde_json::from_str::<Rect>(&json).unwrap(), r);
}
