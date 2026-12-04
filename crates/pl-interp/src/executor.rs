//! M6: минимальный пул воркеров для spawn/await.
//!
//! Это не work-stealing: задания берутся из общего канала. Поведение
//! параллельное, `--threads N` ограничивает число воркеров.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

type Job = Box<dyn FnOnce() + Send + 'static>;

pub struct Executor {
    sender: Mutex<Option<Sender<Job>>>,
    workers: Mutex<Vec<JoinHandle<()>>>,
}

impl Executor {
    pub fn new(threads: usize) -> Self {
        let threads = threads.max(1);
        let (sender, receiver) = mpsc::channel::<Job>();
        let receiver = Arc::new(Mutex::new(receiver));
        let mut workers = Vec::new();
        for _ in 0..threads {
            let receiver = receiver.clone();
            workers.push(thread::spawn(move || {
                loop {
                    let job = {
                        let guard = receiver.lock().expect("executor receiver");
                        guard.recv()
                    };
                    let Ok(job) = job else {
                        break;
                    };
                    let _ = catch_unwind(AssertUnwindSafe(job));
                }
            }));
        }
        Self {
            sender: Mutex::new(Some(sender)),
            workers: Mutex::new(workers),
        }
    }

    pub fn spawn<F, T>(&self, job: F) -> TaskHandle<T>
    where
        F: FnOnce() -> Result<T, String> + Send + 'static,
        T: Send + 'static,
    {
        let (sender, receiver) = mpsc::channel();
        let task = Box::new(move || {
            let result = catch_unwind(AssertUnwindSafe(job))
                .map_err(|_| "задача запаниковала".to_string())
                .and_then(|result| result);
            let _ = sender.send(result);
        });
        if let Some(sender) = self.sender.lock().expect("executor sender").as_ref() {
            let _ = sender.send(task);
        }
        TaskHandle {
            receiver: Mutex::new(Some(receiver)),
        }
    }
}

impl Drop for Executor {
    fn drop(&mut self) {
        if let Ok(mut sender) = self.sender.lock() {
            sender.take();
        }
        if let Ok(mut workers) = self.workers.lock() {
            for worker in workers.drain(..) {
                let _ = worker.join();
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
