//! For tests alone: a wait whose lines all run, whatever the timing.

use std::time::Duration;

use tokio::time::Instant;

/// Waits (at most 20 s) until `done`.
pub(crate) async fn wait_for(mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(20), "never done");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// So the coverage of its loop never depends on how fast what the others wait for comes.
#[tokio::test]
async fn it_looks_until_it_is_done() {
    let mut looks = 0;
    wait_for(|| {
        looks += 1;
        looks == 3
    })
    .await;
    assert_eq!(looks, 3);
}
