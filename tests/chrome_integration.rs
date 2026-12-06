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
