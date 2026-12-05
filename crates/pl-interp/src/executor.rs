//! M6-polish: work-stealing пул воркеров.
//!
//! У каждого воркера своя deque; при пустой очереди он сначала берёт
//! задания из injector, затем крадёт из очередей соседей. Задачи — это
//! обычные OS-thread jobs, а не stackless-корутины, поэтому миграция
//! происходит между задачами, а не внутри await.

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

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
            // Потоки намеренно detached: заблокированный fs-вызов не должен
            // задерживать завершение процесса после отмены задачи.
            let _ = thread::Builder::new()
                .name(format!("pl-blocking-{id}"))
                .stack_size(8 * 1024 * 1024)
                .spawn(move || {
                    loop {
                        let job = receiver.lock().expect("blocking receiver").recv();
                        match job {
                            Ok(job) => job(),
                            Err(_) => break,
                        }
                    }
                });
        }
        Self { sender }
    }

    pub(crate) fn submit<F, T>(&self, job: F) -> Receiver<T>
    where
        F: FnOnce() -> T + Send + 'static,
        T: Send + 'static,
    {
        let (sender, receiver) = mpsc::channel();
        self.sender
            .send(Box::new(move || {
                let _ = sender.send(job());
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
    pub(crate) reactor: Arc<crate::Reactor>,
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
            reactor: Arc::new(crate::Reactor::new().expect("epoll_create1")),
            blocking: BlockingPool::new(threads),
        }
    }

    pub fn spawn<F, T>(&self, job: F) -> TaskHandle<T>
    where
        F: FnOnce() -> Result<T, String> + Send + 'static,
        T: Send + 'static,
    {
        let (sender, receiver) = mpsc::channel();
        let task: Job = Box::new(move || {
            let result = catch_unwind(AssertUnwindSafe(job))
                .map_err(|_| "задача запаниковала".to_string())
                .and_then(|result| result);
            let _ = sender.send(result);
        });

        if self.workers.is_empty() {
            self.injector.lock().expect("injector").push_back(task);
        } else {
            let index = self.next.fetch_add(1, Ordering::Relaxed) % self.workers.len();
            self.workers[index]
                .queue
                .lock()
                .expect("worker queue")
                .push_back(task);
        }

        TaskHandle {
            receiver: Mutex::new(Some(receiver)),
        }
    }
}

fn pop_job(
    id: usize,
    local: &Arc<Mutex<VecDeque<Job>>>,
    all: &[Arc<Mutex<VecDeque<Job>>>],
    injector: &Arc<Mutex<VecDeque<Job>>>,
) -> Option<Job> {
    if let Some(job) = local.lock().ok()?.pop_back() {
        return Some(job);
    }
    if let Some(job) = injector.lock().ok()?.pop_front() {
        return Some(job);
    }
    for offset in 1..all.len() {
        let other = (id + offset) % all.len();
        if let Ok(mut queue) = all[other].lock() {
            if let Some(job) = queue.pop_front() {
                return Some(job);
            }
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
    pub fn join(&self) -> Result<T, String> {
        let receiver = self
            .receiver
            .lock()
            .expect("task receiver")
            .take()
            .ok_or_else(|| "Task уже ожидался (await)".to_string())?;
        match receiver.recv() {
            Ok(Ok(value)) => Ok(value),
            Ok(Err(error)) => Err(error),
            Err(_) => Err("задача завершилась без результата".into()),
        }
    }
}
