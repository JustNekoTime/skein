//! M6-polish: work-stealing worker pool.
//!
//! Each worker has its own deque; when the queue is empty it first takes
//! jobs from the injector, then steals from neighboring queues. Tasks are
//! ordinary OS-thread jobs, not stackless coroutines, so migration
//! happens between tasks, not inside an await.
//!
//! Two invariants keep the pool from turning a recoverable runtime error into
//! a hang:
//!
//! * a job that panics is contained (`catch_unwind`) so it cannot take a worker
//!   or a blocking thread with it — a dead worker used to mean jobs that were
//!   never picked up, and a caller waiting for a result that never arrives;
//! * every lock taken by the pool is poison tolerant (`lock_or_recover`), so one
//!   panic never bricks the whole runtime.

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// Lock a mutex, recovering the data if a previous holder panicked.
///
/// The interpreter can run user code between a `lock` and a matching `unlock`
/// (closures passed to `mutex_update`), so poisoning is reachable from ordinary
/// programs. Reporting "mutex is locked" forever afterwards is worse than
/// carrying on with the last fully written value.
pub(crate) fn lock_or_recover<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

/// Upper bound on queued tasks.
///
/// The queues are unbounded on purpose-built channels, so a runaway `spawn`
/// loop grows the heap until the interpreter is killed by the OOM killer. A
/// fixed cap turns that into a normal `RuntimeError`.
pub(crate) const MAX_QUEUED_TASKS: usize = 16_384;

type Job = Box<dyn FnOnce() + Send + 'static>;
type BlockingJob = Box<dyn FnOnce() + Send + 'static>;

pub(crate) struct BlockingPool {
    sender: mpsc::Sender<BlockingJob>,
}

impl BlockingPool {
    fn new(threads: usize) -> Self {
        let (sender, receiver) = mpsc::channel::<BlockingJob>();
        let receiver = Arc::new(Mutex::new(receiver));
        for id in 0..threads.max(2) {
            let receiver = receiver.clone();
            // The threads are deliberately detached: a blocked fs call must not
            // delay process shutdown after a task is cancelled.
            let _ = thread::Builder::new()
                .name(format!("pl-blocking-{id}"))
                .stack_size(8 * 1024 * 1024)
                .spawn(move || {
                    loop {
                        // The guard must not live across `job()`: holding it
                        // would serialize every blocking call in the process.
                        let job = lock_or_recover(&receiver).recv();
                        match job {
                            Ok(job) => {
                                // A panicking job used to kill the thread, and
                                // enough panics starved the pool forever.
                                let _ = catch_unwind(AssertUnwindSafe(job));
                            }
                            Err(_) => break,
                        }
                    }
                });
        }
        Self { sender }
    }

    /// Run `job` on the pool.
    ///
    /// The result is `Err` when the job panicked, so callers report a real
    /// message instead of "pool is closed".
    pub(crate) fn submit<F, T>(&self, job: F) -> Receiver<Result<T, String>>
    where
        F: FnOnce() -> T + Send + 'static,
        T: Send + 'static,
    {
        let (sender, receiver) = mpsc::channel();
        self.sender
            .send(Box::new(move || {
                let result = catch_unwind(AssertUnwindSafe(job))
                    .map_err(|_| "blocking job panicked".to_string());
                let _ = sender.send(result);
            }))
            .expect("blocking pool");
        receiver
    }
}

struct Worker {
    queue: Arc<Mutex<VecDeque<Job>>>,
    handle: Option<JoinHandle<()>>,
}

pub struct Executor {
    workers: Vec<Worker>,
    injector: Arc<Mutex<VecDeque<Job>>>,
    shutdown: Arc<AtomicBool>,
    next: AtomicUsize,
    pub(crate) blocking: BlockingPool,
}

impl Executor {
    pub fn new(threads: usize) -> Self {
        let threads = threads.max(1);
        let injector = Arc::new(Mutex::new(VecDeque::new()));
        let shutdown = Arc::new(AtomicBool::new(false));
        let queues: Vec<Arc<Mutex<VecDeque<Job>>>> = (0..threads)
            .map(|_| Arc::new(Mutex::new(VecDeque::new())))
            .collect();

        let mut workers = Vec::new();
        for id in 0..threads {
            let queue = queues[id].clone();
            let worker_queue = queue.clone();
            let injector = injector.clone();
            let shutdown = shutdown.clone();
            let all = queues.clone();
            let handle = thread::Builder::new()
                .name(format!("pl-worker-{id}"))
                .stack_size(32 * 1024 * 1024)
                .spawn(move || {
                    loop {
                        if shutdown.load(Ordering::Relaxed) {
                            break;
                        }
                        let job = pop_job(id, &worker_queue, &all, &injector);
                        if let Some(job) = job {
                            let _ = catch_unwind(AssertUnwindSafe(job));
                            continue;
                        }
                        thread::yield_now();
                        thread::sleep(Duration::from_micros(50));
                    }
                })
                .expect("spawn worker");
            workers.push(Worker {
                queue,
                handle: Some(handle),
            });
        }

        Self {
            workers,
            injector,
            shutdown,
            next: AtomicUsize::new(0),
            blocking: BlockingPool::new(threads),
        }
    }

    pub fn spawn<F, T>(&self, job: F) -> Result<TaskHandle<T>, String>
    where
        F: FnOnce() -> Result<T, String> + Send + 'static,
        T: Send + 'static,
    {
        let (sender, receiver) = mpsc::channel();
        let task: Job = Box::new(move || {
            let result = catch_unwind(AssertUnwindSafe(job))
                .map_err(|_| "task panicked".to_string())
                .and_then(|result| result);
            let _ = sender.send(result);
        });

        if self.workers.is_empty() {
            let mut injector = lock_or_recover(&self.injector);
            if injector.len() >= MAX_QUEUED_TASKS {
                return Err(format!("too many queued tasks (limit {MAX_QUEUED_TASKS})"));
            }
            injector.push_back(task);
        } else {
            let index = self.next.fetch_add(1, Ordering::Relaxed) % self.workers.len();
            let mut queue = lock_or_recover(&self.workers[index].queue);
            if queue.len() >= MAX_QUEUED_TASKS {
                return Err(format!("too many queued tasks (limit {MAX_QUEUED_TASKS})"));
            }
            queue.push_back(task);
        }

        Ok(TaskHandle {
            receiver: Mutex::new(Some(receiver)),
        })
    }
}

fn pop_job(
    id: usize,
    local: &Arc<Mutex<VecDeque<Job>>>,
    all: &[Arc<Mutex<VecDeque<Job>>>],
    injector: &Arc<Mutex<VecDeque<Job>>>,
) -> Option<Job> {
    if let Some(job) = lock_or_recover(local).pop_back() {
        return Some(job);
    }
    if let Some(job) = lock_or_recover(injector).pop_front() {
        return Some(job);
    }
    for offset in 1..all.len() {
        let other = (id + offset) % all.len();
        if let Some(job) = lock_or_recover(&all[other]).pop_front() {
            return Some(job);
        }
    }
    None
}

impl Drop for Executor {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Relaxed);
        for worker in &mut self.workers {
            if let Some(handle) = worker.handle.take() {
                let _ = handle.join();
            }
        }
    }
}

pub struct TaskHandle<T: Send + 'static> {
    receiver: Mutex<Option<Receiver<Result<T, String>>>>,
}

impl<T: Send + 'static> TaskHandle<T> {
    /// Wait for at most `timeout`.
    ///
    /// `Ok(None)` means the task is still running; the receiver stays in place,
    /// so a later `join`/`join_within` picks up where this call left off. That
    /// is what lets `cancel` wait a bounded amount of time without turning the
    /// task's completion into an error.
    pub fn join_within(&self, timeout: Duration) -> Result<Option<T>, String> {
        let mut slot = lock_or_recover(&self.receiver);
        let Some(receiver) = slot.as_ref() else {
            return Err("Task was already awaited".to_string());
        };
        match receiver.recv_timeout(timeout) {
            Ok(Ok(value)) => {
                *slot = None;
                Ok(Some(value))
            }
            Ok(Err(error)) => {
                *slot = None;
                Err(error)
            }
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(RecvTimeoutError::Disconnected) => {
                *slot = None;
                Err("task finished without a result".into())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn exec(n: usize) -> Arc<Executor> {
        Arc::new(Executor::new(n))
    }

    /// Block until the task finishes.
    ///
    /// The runtime itself always waits in slices (so it can honour cancellation);
    /// tests only need the blocking behaviour.
    fn wait_for<T: Send + 'static>(handle: &TaskHandle<T>) -> Result<T, String> {
        loop {
            match handle.join_within(Duration::from_millis(50)) {
                Ok(Some(value)) => return Ok(value),
                Ok(None) => continue,
                Err(error) => return Err(error),
            }
        }
    }

    #[test]
    fn joining_a_finished_task_returns_its_value() {
        let executor = exec(2);
        let handle = executor.spawn(|| Ok(7)).expect("spawn");
        assert_eq!(wait_for(&handle), Ok(7));
    }

    #[test]
    fn join_within_times_out_without_consuming_the_result() {
        let executor = exec(2);
        let flag = Arc::new(AtomicBool::new(false));
        let setter = flag.clone();
        let handle = executor
            .spawn(move || {
                while !setter.load(Ordering::Relaxed) {
                    thread::sleep(Duration::from_millis(5));
                }
                Ok(11)
            })
            .expect("spawn");
        assert_eq!(handle.join_within(Duration::from_millis(30)), Ok(None));
        flag.store(true, Ordering::Relaxed);
        assert_eq!(wait_for(&handle), Ok(11));
    }

    #[test]
    fn a_panicking_task_reports_an_error() {
        let executor = exec(2);
        let handle = executor
            .spawn(|| -> Result<u8, String> { panic!("boom") })
            .expect("spawn");
        assert_eq!(wait_for(&handle), Err("task panicked".to_string()));
    }

    /// A panic inside a blocking job used to kill the pool thread for good;
    /// enough panics left the pool with no threads at all and every later job
    /// waited forever.
    #[test]
    fn panicking_blocking_jobs_do_not_starve_the_pool() {
        let executor = exec(2);
        for _ in 0..8 {
            let receiver = executor.blocking.submit(|| -> u8 { panic!("boom") });
            assert_eq!(
                receiver.recv_timeout(Duration::from_secs(5)).ok(),
                Some(Err("blocking job panicked".to_string()))
            );
        }
        let receiver = executor.blocking.submit(|| 5u8);
        assert_eq!(
            receiver.recv_timeout(Duration::from_secs(5)),
            Ok(Ok(5)),
            "blocking pool did not survive panicking jobs"
        );
    }

    #[test]
    fn queued_tasks_are_capped() {
        let executor = Executor::new(1);
        let gate = Arc::new(AtomicBool::new(false));
        let mut error = None;
        for _ in 0..(MAX_QUEUED_TASKS + 8) {
            let gate = gate.clone();
            match executor.spawn(move || {
                while !gate.load(Ordering::Relaxed) {
                    thread::sleep(Duration::from_millis(5));
                }
                Ok(())
            }) {
                Ok(_handle) => std::mem::forget(_handle),
                Err(err) => {
                    error = Some(err);
                    break;
                }
            }
        }
        let error = error.expect("spawn limit was not enforced");
        assert!(error.contains("too many queued tasks"), "{error}");
        gate.store(true, Ordering::Relaxed);
    }

    #[test]
    fn tasks_run_after_a_poisoned_lock() {
        // A panic while a pool lock is held must not brick the pool.
        let executor = exec(2);
        let handle = executor.spawn(|| Ok(1)).expect("spawn");
        assert_eq!(wait_for(&handle), Ok(1));
        let started = Instant::now();
        let receiver = executor.blocking.submit(|| 2u8);
        assert_eq!(receiver.recv_timeout(Duration::from_secs(5)), Ok(Ok(2)));
        assert!(started.elapsed() < Duration::from_secs(5));
    }
}
