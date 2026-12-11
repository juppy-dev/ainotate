use ainotate::geom::Rect;
use ainotate::store::note::*;

fn sample() -> Note {
    Note {
        front: Frontmatter {
            id: 7,
            status: Status::Open,
            kind: Kind::Annotate,
            created: "2026-12-06T16:40:12-08:00".into(),
            url: Some("http://localhost:4321/".into()),
            app: Some("Google Chrome (review)".into()),
            viewport: Some(Viewport {
                width: 1440,
                height: 900,
                dpr: 2.0,
                scroll_x: 0.0,
                scroll_y: 0.0,
            }),
            color_scheme: Some("light".into()),
            reduced_motion: Some(false),
            crop: Rect {
                x: 24.0,
                y: 221.0,
                width: 150.0,
                height: 46.0,
            },
            target: None,
            source: Some(Source {
                file: "src/components/Hero.astro".into(),
                line: Some(42),
                column: Some(5),
                component: Some("Hero".into()),
            }),
            after_skipped: None,
        },
        text: "Hover lift clips the shadow at the bottom".into(),
        agent: Some("Moved the shadow to a pseudo-element.".into()),
        follow_ups: vec![FollowUp {
            at: "2026-12-06T17:10".into(),
            text: "still clips below 400px wide".into(),
        }],
    }
}

#[test]
fn render_then_parse_roundtrips() {
    let n = sample();
    let md = n.render();
    assert!(md.starts_with("---\nid: 7\nstatus: open\nkind: annotate\n"));
    assert!(md.contains("\n---\nHover lift clips the shadow at the bottom\n"));
    assert!(md.contains("\n## Agent\nMoved the shadow to a pseudo-element.\n"));
    assert!(md.contains("\n## Follow-ups\n- 2026-12-06T17:10 — still clips below 400px wide\n"));
    assert_eq!(Note::parse(&md).unwrap(), n);
}

#[test]
fn omits_absent_sections_and_fields() {
    let mut n = sample();
    n.agent = None;
    n.follow_ups.clear();
    n.front.source = None;
    let md = n.render();
    assert!(!md.contains("## Agent") && !md.contains("## Follow-ups") && !md.contains("source:"));
}

#[test]
fn preserves_trailing_newline_in_final_frontmatter_scalar() {
    let mut n = sample();
    n.front.source.as_mut().unwrap().component = Some("Hero\n".into());
    assert_eq!(Note::parse(&n.render()).unwrap(), n);
}

#[test]
fn roundtrips_text_with_reserved_headings() {
    let mut n = sample();
    n.text = "Fix this\n## Agent\n---\n## Follow-ups\nend".into();
    n.agent = None;
    assert_eq!(Note::parse(&n.render()).unwrap().text, n.text);
}

#[test]
fn preserves_literal_backslashes_and_significant_newlines() {
    let mut n = sample();
    n.text = "\n\\## Agent\n\\\\## Follow-ups\n\\unrelated\n\n".into();
    n.agent = Some("\n## Agent\n\\## Follow-ups\n\n".into());
    n.follow_ups.clear();
    let md = n.render();
    assert!(md.contains("\n\\\\## Agent\n\\\\\\## Follow-ups\n\\unrelated\n"));
    assert_eq!(Note::parse(&md).unwrap(), n);
}

#[test]
fn preserves_empty_text_and_an_empty_agent_section() {
    let mut n = sample();
    n.text.clear();
    n.agent = Some(String::new());
    assert_eq!(Note::parse(&n.render()).unwrap(), n);
    n.agent = None;
    n.follow_ups.clear();
    assert_eq!(Note::parse(&n.render()).unwrap(), n);
}

#[test]
fn flattens_follow_up_newlines_and_preserves_dashes_in_text() {
    let mut n = sample();
    n.follow_ups[0].text = "first\nsecond\r\nthird — fourth".into();
    let md = n.render();
    assert!(md.ends_with("- 2026-12-06T17:10 — first second third — fourth\n"));
    n.follow_ups[0].text = "first second third — fourth".into();
    assert_eq!(Note::parse(&md).unwrap(), n);
}

#[test]
fn missing_frontmatter_is_error() {
    assert!(Note::parse("just text").is_err());
}

#[test]
fn after_skip_reason_roundtrips_and_is_omitted_when_absent() {
    let mut n = sample();
    assert!(!n.render().contains("after_skipped"));
    n.front.after_skipped = Some("The element is gone.".into());
    let md = n.render();
    assert!(md.contains("\nafter_skipped: The element is gone.\n"));
    assert_eq!(Note::parse(&md).unwrap(), n);
}
