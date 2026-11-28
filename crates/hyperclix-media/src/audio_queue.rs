//! Bounded live audio queue shared by the decoder and ALSA output.
use super::audio::AudioChunk;
use std::{
    collections::VecDeque,
    io,
    sync::{Arc, Condvar, Mutex},
};

struct State {
    chunks: VecDeque<AudioChunk>,
    sender_alive: bool,
    receiver_alive: bool,
}

struct Queue {
    state: Mutex<State>,
    ready: Condvar,
    capacity: usize,
}

pub(super) struct Sender(Arc<Queue>);
pub(super) struct Receiver(Arc<Queue>);

pub(super) fn channel(capacity: usize) -> (Sender, Receiver) {
    let queue = Arc::new(Queue {
        state: Mutex::new(State {
            chunks: VecDeque::with_capacity(capacity),
            sender_alive: true,
            receiver_alive: true,
        }),
        ready: Condvar::new(),
        capacity,
    });
    (Sender(queue.clone()), Receiver(queue))
}

impl Sender {
    pub fn send(&self, chunk: AudioChunk) -> io::Result<bool> {
        let queue = &self.0;
        let mut state = queue.state.lock().unwrap();
        if !state.receiver_alive {
            return Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "audio output stopped",
            ));
        }
        let discarded = state.chunks.len() >= queue.capacity;
        if discarded {
            state.chunks.pop_front();
        }
        state.chunks.push_back(chunk);
        queue.ready.notify_one();
        Ok(discarded)
    }
}

impl Drop for Sender {
    fn drop(&mut self) {
        self.0.state.lock().unwrap().sender_alive = false;
        self.0.ready.notify_all();
    }
}

impl Receiver {
    pub fn recv(&self) -> Option<AudioChunk> {
        let queue = &self.0;
        let mut state = queue.state.lock().unwrap();
        while state.chunks.is_empty() && state.sender_alive {
            state = queue.ready.wait(state).unwrap();
        }
        state.chunks.pop_front()
    }
}

impl Drop for Receiver {
    fn drop(&mut self) {
        let mut state = self.0.state.lock().unwrap();
        state.receiver_alive = false;
        state.chunks.clear();
    }
}
