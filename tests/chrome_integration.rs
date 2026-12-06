use ainotate::chrome::context::{metrics, node_at, node_rect, parent_element, target_info};
use ainotate::chrome::launch::ReviewChrome;
use futures_util::FutureExt;
use serde_json::json;
use std::{fs, ops::AsyncFnOnce, panic::AssertUnwindSafe, path::Path, time::Duration};
use tokio::time::{sleep, timeout};

async fn with_chrome<F>(stale: bool, verify: F)
where
    F: AsyncFnOnce(&ReviewChrome, &Path, &str) -> (),
{
    let temp = tempfile::tempdir().unwrap();
    let profile = temp.path().join("profile");
    fs::create_dir(&profile).unwrap();
    let fixture = temp.path().join("page.html");
    fs::write(&fixture, include_bytes!("fixtures/page.html")).unwrap();
    let url = format!("file://{}", fixture.display());
    if stale {
        fs::write(profile.join("DevToolsActivePort"), "garbage").unwrap();
    }
    let chrome = ReviewChrome::launch_or_reuse(&profile, &url).await.unwrap();
    let result = AssertUnwindSafe(verify(&chrome, &profile, &url))
        .catch_unwind()
        .await;
    let _ = chrome.cdp.call(None, "Browser.close", json!({})).await;
    timeout(Duration::from_secs(5), async {
        while chrome.is_alive() {
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("isolated Chrome did not close");
    if let Err(panic) = result {
        std::panic::resume_unwind(panic);
    }
}

async fn page(chrome: &ReviewChrome) -> String {
    timeout(Duration::from_secs(5), async {
        loop {
            for session in chrome.page_sessions() {
                let ready = chrome.cdp.call(Some(&session),"Runtime.evaluate",json!({
                    "expression":"document.readyState === 'complete' && !!document.querySelector('#cta')",
                    "returnByValue":true
                })).await.unwrap();
                if ready["result"]["value"] == true { return session; }
            }
            sleep(Duration::from_millis(20)).await;
        }
    }).await.expect("fixture did not attach")
}

#[tokio::test]
#[ignore = "opens an isolated installed Chrome"]
async fn launches_and_attaches_page() {
    with_chrome(false, async |chrome, _, _| {
        assert!(!page(chrome).await.is_empty());
    })
    .await;
}

#[tokio::test]
#[ignore = "opens an isolated installed Chrome"]
async fn second_call_reuses_same_browser() {
    with_chrome(false, async |chrome, profile, url| {
        let second = ReviewChrome::launch_or_reuse(profile, url).await.unwrap();
        assert_eq!(chrome.browser_pid, second.browser_pid);
        timeout(Duration::from_secs(5), async {
            while second.page_sessions().len() < 2 {
                sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();
    })
    .await;
}

#[tokio::test]
#[ignore = "opens an isolated installed Chrome"]
async fn stale_port_file_relaunches() {
    with_chrome(true, async |chrome, _, _| {
        assert!(!page(chrome).await.is_empty());
    })
    .await;
}

#[tokio::test]
#[ignore = "opens an isolated installed Chrome"]
async fn concurrent_launches_share_new_profile() {
    let temp = tempfile::tempdir().unwrap();
    let profile = temp.path().join("profile");
    let (first, second) = tokio::join!(
        ReviewChrome::launch_or_reuse(&profile, "about:blank"),
        ReviewChrome::launch_or_reuse(&profile, "about:blank")
    );
    let first = first.unwrap();
    let other_pid = second.as_ref().ok().map(|chrome| chrome.browser_pid);
    let port_exists = profile.join("DevToolsActivePort").is_file();
    let _ = first.cdp.call(None, "Browser.close", json!({})).await;
    assert_eq!(other_pid, Some(first.browser_pid));
    assert!(port_exists);
}

async fn backend(chrome: &ReviewChrome, session: &str, selector: &str) -> i64 {
    let expression = format!(
        "document.querySelector({})",
        serde_json::to_string(selector).unwrap()
    );
    let object = chrome
        .cdp
        .call(
            Some(session),
            "Runtime.evaluate",
            json!({"expression":expression}),
        )
        .await
        .unwrap();
    let node = chrome
        .cdp
        .call(
            Some(session),
            "DOM.describeNode",
            json!({"objectId":object["result"]["objectId"]}),
        )
        .await
        .unwrap();
    node["node"]["backendNodeId"].as_i64().unwrap()
}

#[tokio::test]
#[ignore = "opens an isolated installed Chrome"]
async fn target_info_for_cta() {
    with_chrome(false, async |chrome, _, url| {
        let session = page(chrome).await;
        let window = metrics(&chrome.cdp, &session).await.unwrap();
        assert_eq!(window.url, url);
        assert!(window.inner_w > 0. && window.dpr > 0.);
        let id = backend(chrome, &session, "#cta").await;
        let (target, source) = target_info(&chrome.cdp, &session, id).await.unwrap();
        assert_eq!(target.selector, "#cta");
        assert_eq!(target.tag, "button");
        assert!(target.bbox.width > 0.);
        let source = source.unwrap();
        assert_eq!(source.file, "/proj/src/components/Hero.astro");
        assert_eq!(
            (source.line, source.column, source.component.as_deref()),
            (Some(42), Some(5), Some("Hero"))
        );
        let dropped = [
            "none",
            "normal",
            "auto",
            "0px",
            "0px 0px",
            "rgba(0, 0, 0, 0)",
            "static",
            "visible",
            "1",
            "0s",
            "all 0s ease 0s",
        ];
        assert!(
            target
                .styles
                .values()
                .all(|v| !dropped.contains(&v.as_str()))
        );
    })
    .await;
}

#[tokio::test]
#[ignore = "opens an isolated installed Chrome"]
async fn target_info_for_span_uses_ancestor_source() {
    with_chrome(false, async |chrome, _, _| {
        let session = page(chrome).await;
        let id = backend(chrome, &session, "#cta span").await;
        let (target, source) = target_info(&chrome.cdp, &session, id).await.unwrap();
        assert_eq!(target.tag, "span");
        assert_eq!(source.unwrap().line, Some(42));
    })
    .await;
}

#[tokio::test]
#[ignore = "opens an isolated installed Chrome"]
async fn selector_for_second_card_is_unique() {
    with_chrome(false, async |chrome, _, _| {
        let session = page(chrome).await;
        let id = backend(chrome, &session, "li:nth-child(2)").await;
        let (target, _) = target_info(&chrome.cdp, &session, id).await.unwrap();
        assert!(target.selector.contains(":nth-of-type(2)"));
        let expression = format!(
            "document.querySelectorAll({}).length",
            serde_json::to_string(&target.selector).unwrap()
        );
        let result = chrome
            .cdp
            .call(
                Some(&session),
                "Runtime.evaluate",
                json!({"expression":expression}),
            )
            .await
            .unwrap();
        assert_eq!(result["result"]["value"], 1);
    })
    .await;
}

#[tokio::test]
#[ignore = "opens an isolated installed Chrome"]
async fn node_at_center_of_cta_is_inside_cta() {
    with_chrome(false, async |chrome, _, _| {
        let session = page(chrome).await;
        let button = backend(chrome, &session, "#cta").await;
        let rect = node_rect(&chrome.cdp, &session, button).await.unwrap();
        let point = (rect.x + rect.width / 2., rect.y + rect.height / 2.);
        let mut id = node_at(&chrome.cdp, &session, point)
            .await
            .unwrap()
            .unwrap();
        while id != button {
            id = parent_element(&chrome.cdp, &session, id)
                .await
                .unwrap()
                .expect("point did not hit button");
        }
    })
    .await;
}
