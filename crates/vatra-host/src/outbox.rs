//! Lines on their way to one client. It never blocks the one who adds: a client that falls too far
//! behind is marked and dropped.

use std::{
    collections::VecDeque,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
};

const MAX_LINES: usize = 4096;
const MAX_BYTES: usize = 8 * 1024 * 1024;

#[derive(Default)]
struct Queue {
    lines: VecDeque<Arc<str>>,
    bytes: usize,
    too_slow: bool,
    /// Nothing more comes; send what is here.
    finished: bool,
    /// The client is gone.
    closed: bool,
}

#[derive(Default)]
pub struct Outbox {
    queue: Mutex<Queue>,
    changed: Condvar,
}

pub enum Next {
    Line(Arc<str>),
    TooSlow,
    End,
}

impl Outbox {
    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `false` when the client should be forgotten.
    pub fn push(&self, line: Arc<str>) -> bool {
        let mut queue = self.lock();
        if queue.closed || queue.too_slow || queue.finished {
            return false;
        }
        // One big line, such as a screen, always fits into an empty queue.
        if queue.lines.len() >= MAX_LINES || (queue.bytes + line.len() > MAX_BYTES && !queue.lines.is_empty()) {
            queue.too_slow = true;
            queue.lines.clear();
        } else {
            queue.bytes += line.len();
            queue.lines.push_back(line);
        }
        self.changed.notify_all();
        !queue.too_slow
    }

    pub fn finish(&self) {
        self.lock().finished = true;
        self.changed.notify_all();
    }

    pub fn close(&self) {
        self.lock().closed = true;
        self.changed.notify_all();
    }

    pub fn too_slow(&self) -> bool {
        self.lock().too_slow
    }

    pub fn next(&self) -> Next {
        let mut queue = self.lock();
        loop {
            if queue.closed {
                return Next::End;
            }
            if queue.too_slow {
                return Next::TooSlow;
            }
            if let Some(line) = queue.lines.pop_front() {
                queue.bytes -= line.len();
                return Next::Line(line);
            }
            if queue.finished {
                return Next::End;
            }
            queue = self.changed.wait(queue).unwrap_or_else(PoisonError::into_inner);
        }
    }
}
