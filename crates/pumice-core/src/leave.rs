//! Ending the process without leaving half-changed files behind.

use pumice_base::prelude::*;
use pumice_base::tasks::TaskState;
use std::time::Duration;

/// Downloads go on for this long. They continue where they stopped the next time.
pub const DOWNLOADS_MAY_TAKE: Duration = Duration::from_secs(20);

/// Nothing is lost when these end at once: they wait for a person, or work on copies.
const LET_GO: &[&str] = &["accounts.login", "tunnels.start", "lab.run", "timeline.bisect", "content.awaitDownload", "packs.awaitManual"];

/// Mostly downloads of files that can be downloaded again.
const DOWNLOADS: &[&str] = &["instance.install", "java.install", "horizon.install"];

/// Servers have their own way to end, see `pumice_hosting::shutdown`.
const SERVERS: &[&str] = &["hosting.start", "hosting.stop"];

fn running(ctx: &Ctx) -> Vec<TaskInfo> {
    let is = |t: &TaskInfo| t.state == TaskState::Running && !SERVERS.contains(&t.kind.as_str());
    ctx.tasks.list().into_iter().filter(is).collect()
}

pub fn unfinished(ctx: &Ctx) -> Vec<TaskInfo> {
    running(ctx).into_iter().filter(|t| !LET_GO.contains(&t.kind.as_str())).collect()
}

/// Wait for every task. Only downloads have a limit: anything else may be in the middle of replacing
/// the user's files, however long that takes.
pub async fn finish(ctx: &Ctx, downloads: Duration) {
    let limit = tokio::time::Instant::now() + downloads;
    loop {
        // Looked up again each time, because a task may start another one.
        let left = running(ctx);
        let Some(first) = left.first() else { return };
        let late = tokio::time::Instant::now() >= limit;
        for t in &left {
            let kind = t.kind.as_str();
            if LET_GO.contains(&kind) || late && DOWNLOADS.contains(&kind) {
                let _ = ctx.tasks.cancel(&t.id);
            }
        }
        let _ = tokio::time::timeout(Duration::from_millis(500), ctx.tasks.wait(&first.id)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn task(ctx: &Ctx, kind: &'static str, ms: u64) -> String {
        ctx.tasks
            .spawn(ctx, TaskSpec::new(kind, Text::raw(kind)), move |_, t| async move {
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_millis(ms)) => Ok(()),
                    _ = t.cancelled() => Err(Error::cancelled()),
                }
            })
            .id
    }

    #[tokio::test]
    async fn waits_for_files_and_lets_go_of_the_rest() {
        let d = tempfile::tempdir().unwrap();
        let ctx = App::for_tests(d.path());
        finish(&ctx, Duration::ZERO).await;
        let restore = task(&ctx, "worlds.restore", 900);
        let login = task(&ctx, "accounts.login", 60_000);
        let game = task(&ctx, "instance.install", 60_000);
        let server = task(&ctx, "hosting.start", 60_000);
        let names: Vec<_> = unfinished(&ctx).into_iter().map(|t| t.kind).collect();
        assert!(names.len() == 2 && !names.contains(&"accounts.login".to_string()), "{names:?}");

        let t = Instant::now();
        finish(&ctx, Duration::from_millis(300)).await;
        assert!((800..10_000).contains(&t.elapsed().as_millis()), "{:?}", t.elapsed());
        let state = |id: &str| ctx.tasks.get(id).unwrap().state;
        assert_eq!(state(&restore), TaskState::Done);
        assert_eq!((state(&login), state(&game)), (TaskState::Cancelled, TaskState::Cancelled));
        assert_eq!(state(&server), TaskState::Running, "the servers are ended by their own crate");
    }
}
