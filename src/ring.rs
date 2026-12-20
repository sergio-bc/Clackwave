//! Fixed-size lock-free single-producer / single-consumer ring buffer.
//!
//! The input thread is the only producer; the audio thread is the only consumer. Push and pop
//! never allocate, lock, or block. Full push returns the rejected value to the caller.

use std::cell::UnsafeCell;
use std::mem::MaybeUninit;
use std::sync::atomic::{AtomicUsize, Ordering};

pub struct SpscRing<T, const N: usize> {
    buf: [UnsafeCell<MaybeUninit<T>>; N],
    /// Consumer position (next slot to read).
    head: AtomicUsize,
    /// Producer position (next slot to write).
    tail: AtomicUsize,
}

// Safety: access to each slot is coordinated between exactly one producer and one consumer via
// the release/acquire head/tail indices. T must be Send so it can move between threads.
unsafe impl<T: Send, const N: usize> Sync for SpscRing<T, N> {}

impl<T, const N: usize> SpscRing<T, N> {
    pub fn new() -> Self {
        assert!(N >= 2 && N.is_power_of_two(), "ring capacity must be a power of two >= 2");
        Self {
            buf: [const { UnsafeCell::new(MaybeUninit::uninit()) }; N],
            head: AtomicUsize::new(0),
            tail: AtomicUsize::new(0),
        }
    }

    /// Producer-only: append `value`. Returns `Err(value)` when the ring is full.
    pub fn push(&self, value: T) -> Result<(), T> {
        let mask = N - 1;
        let tail = self.tail.load(Ordering::Relaxed);
        let next = tail.wrapping_add(1) & mask;
        if next == self.head.load(Ordering::Acquire) {
            return Err(value);
        }
        // Safety: this slot is not readable by the consumer until tail is published below, and
        // the producer owns it exclusively while tail points at it.
        unsafe {
            (*self.buf[tail & mask].get()).write(value);
        }
        self.tail.store(next, Ordering::Release);
        Ok(())
    }

    /// Consumer-only: remove the oldest value, or `None` if empty.
    pub fn pop(&self) -> Option<T> {
        let mask = N - 1;
        let head = self.head.load(Ordering::Relaxed);
        if head == self.tail.load(Ordering::Acquire) {
            return None;
        }
        // Safety: tail publication guarantees this slot was initialized; the producer cannot
        // reuse it until head is advanced below.
        let value = unsafe { (*self.buf[head & mask].get()).assume_init_read() };
        self.head.store(head.wrapping_add(1) & mask, Ordering::Release);
        Some(value)
    }

    pub fn is_empty(&self) -> bool {
        self.head.load(Ordering::Acquire) == self.tail.load(Ordering::Acquire)
    }

    /// Approximate item count (used for diagnostics only).
    pub fn approx_len(&self) -> usize {
        let head = self.head.load(Ordering::Acquire);
        let tail = self.tail.load(Ordering::Acquire);
        tail.wrapping_sub(head) & (N - 1)
    }
}

impl<T, const N: usize> Default for SpscRing<T, N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T, const N: usize> Drop for SpscRing<T, N> {
    fn drop(&mut self) {
        while self.pop().is_some() {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn fifo_and_wrap_around() {
        let ring: SpscRing<u32, 4> = SpscRing::new();
        assert!(ring.is_empty());
        assert_eq!(ring.pop(), None);
        // Capacity is N-1 = 3 usable slots.
        assert!(ring.push(1).is_ok());
        assert!(ring.push(2).is_ok());
        assert!(ring.push(3).is_ok());
        assert_eq!(ring.push(4), Err(4), "full ring must return the value");
        assert_eq!(ring.pop(), Some(1));
        assert!(ring.push(4).is_ok());
        assert_eq!(ring.pop(), Some(2));
        assert!(ring.push(5).is_ok());
        assert_eq!(ring.pop(), Some(3));
        assert_eq!(ring.pop(), Some(4));
        assert_eq!(ring.pop(), Some(5));
        assert!(ring.is_empty());
        // Wrap indices many times.
        for round in 0..50u32 {
            for i in 0..3 {
                assert!(ring.push(round * 10 + i).is_ok());
            }
            for i in 0..3 {
                assert_eq!(ring.pop(), Some(round * 10 + i));
            }
        }
    }

    #[test]
    fn interleaved_small_ring() {
        let ring: SpscRing<u8, 2> = SpscRing::new();
        for i in 0..1000u32 {
            let v = (i % 251) as u8;
            assert!(ring.push(v).is_ok());
            assert_eq!(ring.pop(), Some(v));
            assert_eq!(ring.pop(), None);
        }
    }

    #[test]
    fn drops_payloads_cleanly() {
        let ring: SpscRing<String, 4> = SpscRing::new();
        ring.push("a".to_string()).unwrap();
        ring.push("b".to_string()).unwrap();
        drop(ring); // Must not leak or double-drop.
    }

    #[test]
    fn cross_thread_fifo() {
        let ring: Arc<SpscRing<u32, 1024>> = Arc::new(SpscRing::new());
        let producer = Arc::clone(&ring);
        let handle = std::thread::spawn(move || {
            for i in 0..100_000u32 {
                // Retry when full (consumer is running concurrently).
                let mut v = i;
                loop {
                    match producer.push(v) {
                        Ok(()) => break,
                        Err(back) => {
                            v = back;
                            std::hint::spin_loop();
                        }
                    }
                }
            }
        });
        let mut expected = 0u32;
        let mut idle = 0u32;
        while expected < 100_000 {
            match ring.pop() {
                Some(v) => {
                    assert_eq!(v, expected, "FIFO order broken");
                    expected += 1;
                    idle = 0;
                }
                None => {
                    idle += 1;
                    if idle > 10_000 {
                        std::thread::yield_now();
                        idle = 0;
                    }
                }
            }
        }
        handle.join().unwrap();
        assert_eq!(ring.pop(), None);
    }
}
