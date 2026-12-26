// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! One small tokio runtime for the crates that talk to servers. Nothing outside of `remote`
//! uses it.

use std::future::Future;
use std::pin::pin;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use tokio::runtime::{Builder, Runtime};

use super::{Error, Result, Step};

/// How long one answer may take.
pub const PATIENCE: Duration = Duration::from_secs(30);
const LOOK_EVERY: Duration = Duration::from_millis(150);

fn runtime() -> Result<&'static Runtime> {
    static RUNTIME: OnceLock<Option<Runtime>> = OnceLock::new();
    let start = || {
        let mut builder = Builder::new_multi_thread();
        let builder = builder.worker_threads(1).thread_name("servers");
        builder.enable_all().build().ok()
    };
    let runtime = RUNTIME.get_or_init(start).as_ref();
    runtime.ok_or_else(|| Error::other("the network part of usrfm cannot start"))
}

/// Waits on this thread until the work is done. Never call this on the thread of the window.
pub fn block_on<T>(work: impl Future<Output = Result<T>>) -> Result<T> {
    runtime()?.block_on(work)
}

/// Runs something that is dropped with its last user, for example a closing connection.
pub fn spawn(work: impl Future<Output = ()> + Send + 'static) {
    if let Ok(runtime) = runtime() {
        runtime.spawn(work);
    }
}

/// One answer of the server.
pub async fn timely<T>(work: impl Future<Output = Result<T>>) -> Result<T> {
    match tokio::time::timeout(PATIENCE, work).await {
        Ok(result) => result,
        Err(_) => Err(silent()),
    }
}

/// Like `timely`, but the user can also stop it.
pub async fn patient<T>(
    work: impl Future<Output = Result<T>>,
    limit: Duration,
    step: &mut dyn FnMut(u64) -> bool,
) -> Result<T> {
    let mut work = pin!(work);
    let start = Instant::now();
    loop {
        if let Ok(result) = tokio::time::timeout(LOOK_EVERY, &mut work).await {
            return result;
        }
        if !step(0) {
            return Err(Error::Stopped);
        }
        if start.elapsed() > limit {
            return Err(silent());
        }
    }
}

/// Tells the progress and whether to go on.
pub fn go_on(step: Step, bytes: u64) -> Result<()> {
    if step(bytes) {
        Ok(())
    } else {
        Err(Error::Stopped)
    }
}

fn silent() -> Error {
    Error::Offline("the server does not answer".into())
}
