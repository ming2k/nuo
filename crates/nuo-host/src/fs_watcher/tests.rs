use super::*;

#[tokio::test]
async fn watcher_lifecycle_and_debounce() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let watch_dir = tmp.path().join("watch_target");
    std::fs::create_dir_all(&watch_dir).unwrap();

    let hub = FsWatcher::new(Duration::from_millis(50)).expect("create hub");
    let mut sub = hub.subscribe();
    sub.watch(&watch_dir, true).expect("watch dir");
    assert!(hub.is_watching(&watch_dir));
    assert!(sub.is_watching(&watch_dir));
    assert_eq!(hub.watched_path_count(), 1);
    assert_eq!(hub.total_ref_count(), 1);

    let test_file = watch_dir.join("test.txt");
    std::fs::write(&test_file, b"hello").unwrap();

    let event = tokio::time::timeout(Duration::from_millis(500), sub.recv())
        .await
        .expect("timeout waiting for fs event")
        .expect("receive fs event");

    assert!(event.paths.iter().any(|p| p.ends_with("test.txt")));

    sub.unwatch(&watch_dir, true);
    assert!(!sub.is_watching(&watch_dir));
    assert!(!hub.is_watching(&watch_dir));
    assert_eq!(hub.watched_path_count(), 0);
    assert_eq!(hub.total_ref_count(), 0);
}

#[tokio::test]
async fn watcher_ignores_file_reads() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let watch_dir = tmp.path().join("watch_read_target");
    std::fs::create_dir_all(&watch_dir).unwrap();
    let test_file = watch_dir.join("read_only.txt");
    std::fs::write(&test_file, b"sample content").unwrap();

    let hub = FsWatcher::new(Duration::from_millis(50)).expect("create hub");
    let mut sub = hub.subscribe();
    sub.watch(&watch_dir, true).expect("watch dir");

    let _ = std::fs::read_to_string(&test_file);

    let result = tokio::time::timeout(Duration::from_millis(150), sub.recv()).await;
    assert!(result.is_err(), "file reads must not generate fs events");
}

#[tokio::test]
async fn subscription_drop_unwatches_raii_and_shares_refcounts() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let shared_dir = tmp.path().join("shared");
    let private_dir = tmp.path().join("private");
    std::fs::create_dir_all(&shared_dir).unwrap();
    std::fs::create_dir_all(&private_dir).unwrap();

    let hub = FsWatcher::new(Duration::from_millis(50)).expect("create hub");

    let mut sub_a = hub.subscribe();
    sub_a.watch(&shared_dir, false).expect("sub_a watch shared");
    // Repeated watch on the same subscription is idempotent.
    sub_a
        .watch(&shared_dir, false)
        .expect("sub_a idempotent watch");
    sub_a
        .watch(&private_dir, true)
        .expect("sub_a watch private");

    assert_eq!(hub.watched_path_count(), 2);
    assert_eq!(hub.total_ref_count(), 2);

    let mut sub_b = hub.subscribe();
    // Upgrade shared_dir from NonRecursive to Recursive.
    sub_b
        .watch(&shared_dir, true)
        .expect("sub_b upgrade shared");
    assert_eq!(hub.watched_path_count(), 2);
    assert_eq!(hub.total_ref_count(), 3);

    // Dropping sub_b downgrades shared_dir back to NonRecursive while keeping it watched.
    drop(sub_b);
    assert!(hub.is_watching(&shared_dir));
    assert_eq!(hub.watched_path_count(), 2);
    assert_eq!(hub.total_ref_count(), 2);

    // Dropping sub_a releases all remaining watches cleanly.
    drop(sub_a);
    assert!(!hub.is_watching(&shared_dir));
    assert!(!hub.is_watching(&private_dir));
    assert_eq!(hub.watched_path_count(), 0);
    assert_eq!(hub.total_ref_count(), 0);
}

#[tokio::test]
async fn subscriptions_isolate_events_by_watched_root() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let dir_a = tmp.path().join("ws_a");
    let dir_b = tmp.path().join("ws_b");
    std::fs::create_dir_all(&dir_a).unwrap();
    std::fs::create_dir_all(&dir_b).unwrap();

    let hub = FsWatcher::new(Duration::from_millis(40)).expect("create hub");
    let mut sub_a = hub.subscribe();
    let mut sub_b = hub.subscribe();
    sub_a.watch(&dir_a, true).expect("watch dir_a");
    sub_b.watch(&dir_b, true).expect("watch dir_b");

    // Mutate only dir_b.
    std::fs::write(dir_b.join("changed.txt"), b"b").unwrap();

    // sub_b receives the event.
    let ev_b = tokio::time::timeout(Duration::from_millis(500), sub_b.recv())
        .await
        .expect("sub_b should receive event")
        .expect("sub_b event");
    assert!(ev_b.paths.iter().any(|p| p.ends_with("changed.txt")));

    // sub_a must NOT wake up for dir_b's mutation ([INV-WATCH-04]).
    let ev_a = tokio::time::timeout(Duration::from_millis(150), sub_a.recv()).await;
    assert!(
        ev_a.is_err(),
        "sub_a must not receive events from unrelated workspace dir_b"
    );
}

#[tokio::test]
async fn upgrade_and_downgrade_recursive_mode_delivers_expected_events() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("tree");
    let nested = root.join("level1/level2");
    std::fs::create_dir_all(&nested).unwrap();

    let hub = FsWatcher::new(Duration::from_millis(40)).expect("create hub");

    // Start with a non-recursive watch on `root`.
    let mut non_rec = hub.subscribe();
    non_rec.watch(&root, false).expect("non-recursive watch");

    // Upgrade the same root via a second recursive subscription.
    let mut rec = hub.subscribe();
    rec.watch(&root, true).expect("upgrade to recursive");

    // Mutate a deeply nested file: `rec` MUST receive it, `non_rec` MUST NOT.
    std::fs::write(nested.join("deep.txt"), b"hello").unwrap();
    let ev_rec = tokio::time::timeout(Duration::from_millis(500), rec.recv())
        .await
        .expect("recursive subscriber must receive deep event after upgrade")
        .expect("rec event");
    assert!(ev_rec.paths.iter().any(|p| p.ends_with("deep.txt")));

    let ev_non_rec = tokio::time::timeout(Duration::from_millis(120), non_rec.recv()).await;
    assert!(
        ev_non_rec.is_err(),
        "non-recursive subscriber must not receive deeply nested events"
    );

    // Drop `rec` to downgrade `root` back to NonRecursive.
    drop(rec);
    assert!(hub.is_watching(&root));

    // Mutate a direct child of `root`: `non_rec` must still receive it after downgrade.
    std::fs::write(root.join("top.txt"), b"top").unwrap();
    let ev_top = tokio::time::timeout(Duration::from_millis(500), non_rec.recv())
        .await
        .expect("non-recursive subscriber must still receive top-level events after downgrade")
        .expect("top event");
    assert!(ev_top.paths.iter().any(|p| p.ends_with("top.txt")));
}

#[tokio::test]
async fn debounce_flushes_under_sustained_writes_without_starvation() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let dir = tmp.path().join("burst");
    std::fs::create_dir_all(&dir).unwrap();

    // 50ms debounce -> max_wait = 200ms.
    let hub = FsWatcher::new(Duration::from_millis(50)).expect("create hub");
    let mut sub = hub.subscribe();
    sub.watch(&dir, true).expect("watch burst dir");

    let writer_dir = dir.clone();
    let writer = tokio::spawn(async move {
        // Write every 15ms for 450ms: pure trailing-edge debounce would starve
        // until 500ms; max-wait ceiling must flush around ~200ms.
        for i in 0..30 {
            let _ = std::fs::write(writer_dir.join("stream.txt"), format!("{i}"));
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
    });

    let started = tokio::time::Instant::now();
    let ev = tokio::time::timeout(Duration::from_millis(380), sub.recv())
        .await
        .expect("sustained writes must flush within max_wait ceiling without starvation")
        .expect("fs event");
    assert!(ev.paths.iter().any(|p| p.ends_with("stream.txt")));
    assert!(
        started.elapsed() < Duration::from_millis(380),
        "flush happened too late: {:?}",
        started.elapsed()
    );

    let _ = writer.await;
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn multiplexed_hub_holds_at_most_one_inotify_fd() {
    fn count_inotify_fds() -> usize {
        std::fs::read_dir("/proc/self/fd")
            .expect("read /proc/self/fd")
            .filter_map(|e| e.ok())
            .filter(|e| {
                std::fs::read_link(e.path())
                    .ok()
                    .and_then(|p| p.to_str().map(|s| s.contains("inotify")))
                    .unwrap_or(false)
            })
            .count()
    }

    let tmp = tempfile::tempdir().expect("tempdir");
    let dirs: Vec<PathBuf> = (0..10)
        .map(|i| {
            let d = tmp.path().join(format!("dir_{i}"));
            std::fs::create_dir_all(&d).unwrap();
            d
        })
        .collect();

    let baseline = count_inotify_fds();
    let hub = FsWatcher::new(Duration::from_millis(50)).expect("create hub");

    let mut subs = Vec::new();
    for _ in 0..20 {
        let mut sub = hub.subscribe();
        for d in &dirs {
            sub.watch(d, false).expect("watch dir");
        }
        subs.push(sub);
    }

    let with_20_subs = count_inotify_fds();
    assert!(
        with_20_subs <= baseline + 1,
        "20 subscriptions on one FsWatcher must open at most 1 inotify fd (baseline={baseline}, now={with_20_subs})"
    );
    assert_eq!(hub.watched_path_count(), 10);
    assert_eq!(hub.total_ref_count(), 200);

    drop(subs);
    assert_eq!(hub.watched_path_count(), 0);
    assert_eq!(hub.total_ref_count(), 0);
    drop(hub);
}
