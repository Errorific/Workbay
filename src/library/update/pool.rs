use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;

use super::{ProjectUpdate, UpdateOptions, UpdateStatus, update_project};
use crate::library::Listed;

/// What a worker pool produced.
pub(super) struct UpdateOutcome {
    /// Results by discovery index, absent for projects never started.
    pub(super) results: Vec<Option<ProjectUpdate>>,
    /// Whether the failure threshold stopped fresh scheduling.
    pub(super) stopped: bool,
}

/// Runs project updates on a bounded worker pool, calling `on_result` on this
/// thread as each result arrives.
pub(super) fn collect_updates<F>(
    discovered: &[Listed],
    options: UpdateOptions,
    on_result: &mut F,
) -> UpdateOutcome
where
    F: FnMut(&ProjectUpdate),
{
    let workers = options.threads.max(1).min(discovered.len());
    let (job_tx, job_rx) = mpsc::channel::<usize>();
    let job_rx = Arc::new(Mutex::new(job_rx));
    let (result_tx, result_rx) = mpsc::channel::<(usize, ProjectUpdate)>();
    let mut pool = WorkerPool {
        job_tx,
        result_rx,
        options,
        project_count: discovered.len(),
        workers,
        next: 0,
        active: 0,
        failures: 0,
        stopped: false,
    };
    let mut results: Vec<Option<ProjectUpdate>> = (0..discovered.len()).map(|_| None).collect();
    let mut stopped = false;

    thread::scope(|scope| {
        for _ in 0..workers {
            let job_rx = Arc::clone(&job_rx);
            let result_tx = result_tx.clone();
            scope.spawn(move || work(discovered, &job_rx, &result_tx));
        }
        drop(result_tx);
        pool.run(&mut results, on_result);
        stopped = pool.stopped;
        drop(pool);
    });

    UpdateOutcome { results, stopped }
}

/// Updates jobs from the shared queue until the queue closes.
fn work(
    discovered: &[Listed],
    job_rx: &Arc<Mutex<Receiver<usize>>>,
    result_tx: &Sender<(usize, ProjectUpdate)>,
) {
    while let Some(index) = next_job(job_rx) {
        let result = update_project(&discovered[index].name, &discovered[index].path);
        if result_tx.send((index, result)).is_err() {
            break;
        }
    }
}

/// Receives the next project index, or `None` once scheduling has finished.
fn next_job(job_rx: &Arc<Mutex<Receiver<usize>>>) -> Option<usize> {
    let receiver = job_rx.lock().expect("job queue lock");
    receiver.recv().ok()
}

/// State the main thread uses to schedule updates and collect their results.
struct WorkerPool {
    job_tx: Sender<usize>,
    result_rx: Receiver<(usize, ProjectUpdate)>,
    options: UpdateOptions,
    project_count: usize,
    workers: usize,
    next: usize,
    active: usize,
    failures: usize,
    stopped: bool,
}

impl WorkerPool {
    /// Starts as many jobs as there are free workers, unless scheduling stopped.
    fn dispatch(&mut self) {
        while self.can_dispatch() {
            if self.job_tx.send(self.next).is_err() {
                self.stopped = true;
                break;
            }
            self.next += 1;
            self.active += 1;
        }
    }

    /// Whether another project may start now.
    fn can_dispatch(&self) -> bool {
        !self.stopped && self.next < self.project_count && self.active < self.workers
    }

    /// Records one finished project and checks the failure threshold.
    fn complete(&mut self, result: &ProjectUpdate) {
        self.active -= 1;
        if result.status != UpdateStatus::Failed {
            return;
        }
        self.failures += 1;
        if !self.options.continue_on_failure && self.failures >= self.options.failure_threshold {
            self.stopped = true;
        }
    }

    /// Runs the scheduling loop until every started project has reported.
    fn run<F>(&mut self, results: &mut [Option<ProjectUpdate>], on_result: &mut F)
    where
        F: FnMut(&ProjectUpdate),
    {
        while self.next < self.project_count || self.active > 0 {
            self.dispatch();
            if self.active == 0 {
                break;
            }
            let Ok((index, result)) = self.result_rx.recv() else {
                break;
            };
            self.complete(&result);
            on_result(&result);
            results[index] = Some(result);
        }
    }
}
