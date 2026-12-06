use ainotate::app::status_item::status_title;

#[test]
fn status_title_formats() {
    assert_eq!(status_title(false, 0), "◎");
    assert_eq!(status_title(true, 0), "◎ 0");
    assert_eq!(status_title(true, 3), "◎ 3");
}
