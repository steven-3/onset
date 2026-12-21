use inflect_core::Result;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum OverflowPolicy {
    #[default]
    DropOldest,
    DropNewest,
}

#[derive(Debug)]
pub struct AudioRingBuffer {
    buf: Vec<f32>,
    head: usize,
    len: usize,
    capacity: usize,
    policy: OverflowPolicy,
    dropped: u64,
}

impl AudioRingBuffer {
    pub fn new(capacity: usize) -> Self {
        Self::with_policy(capacity, OverflowPolicy::DropOldest)
    }

    pub fn with_policy(capacity: usize, policy: OverflowPolicy) -> Self {
        Self {
            buf: vec![0.0; capacity],
            head: 0,
            len: 0,
            capacity,
            policy,
            dropped: 0,
        }
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn overflow_policy(&self) -> OverflowPolicy {
        self.policy
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    pub fn clear(&mut self) {
        self.head = 0;
        self.len = 0;
    }

    pub fn push(&mut self, samples: &[f32]) -> Result<usize> {
        if samples.is_empty() {
            return Ok(0);
        }
        if self.capacity == 0 {
            self.dropped = self.dropped.saturating_add(samples.len() as u64);
            return Ok(0);
        }

        match self.policy {
            OverflowPolicy::DropNewest => {
                let free = self.capacity - self.len;
                let to_write = samples.len().min(free);
                let lost = samples.len() - to_write;
                self.dropped = self.dropped.saturating_add(lost as u64);
                self.write_wrapped(&samples[..to_write]);
                Ok(to_write)
            }
            OverflowPolicy::DropOldest => {
                if samples.len() >= self.capacity {
                    let lost = self.len + (samples.len() - self.capacity);
                    self.dropped = self.dropped.saturating_add(lost as u64);
                    let tail = &samples[samples.len() - self.capacity..];
                    self.buf.copy_from_slice(tail);
                    self.head = 0;
                    self.len = self.capacity;
                    return Ok(self.capacity);
                }

                let total = self.len + samples.len();
                if total > self.capacity {
                    let overflow = total - self.capacity;
                    self.head = (self.head + overflow) % self.capacity;
                    self.len -= overflow;
                    self.dropped = self.dropped.saturating_add(overflow as u64);
                }
                self.write_wrapped(samples);
                Ok(samples.len())
            }
        }
    }

    pub fn drain(&mut self, out: &mut Vec<f32>) -> Result<usize> {
        if self.len == 0 {
            return Ok(0);
        }

        out.reserve(self.len);
        let first_len = self.len.min(self.capacity - self.head);
        out.extend_from_slice(&self.buf[self.head..self.head + first_len]);
        let second_len = self.len - first_len;
        if second_len > 0 {
            out.extend_from_slice(&self.buf[..second_len]);
        }

        let drained = self.len;
        self.head = 0;
        self.len = 0;
        Ok(drained)
    }

    fn write_wrapped(&mut self, samples: &[f32]) {
        if samples.is_empty() {
            return;
        }
        let write_pos = (self.head + self.len) % self.capacity;
        let first_len = samples.len().min(self.capacity - write_pos);
        self.buf[write_pos..write_pos + first_len].copy_from_slice(&samples[..first_len]);
        let second_len = samples.len() - first_len;
        if second_len > 0 {
            self.buf[..second_len].copy_from_slice(&samples[first_len..]);
        }
        self.len += samples.len();
    }
}

pub struct SpscProducer {
    inner: rtrb::Producer<f32>,
    dropped: Arc<AtomicU64>,
}

pub struct SpscConsumer {
    inner: rtrb::Consumer<f32>,
    dropped: Arc<AtomicU64>,
}

pub fn spsc_ring(capacity: usize) -> (SpscProducer, SpscConsumer) {
    let (producer, consumer) = rtrb::RingBuffer::new(capacity);
    let dropped = Arc::new(AtomicU64::new(0));
    (
        SpscProducer {
            inner: producer,
            dropped: Arc::clone(&dropped),
        },
        SpscConsumer {
            inner: consumer,
            dropped,
        },
    )
}

impl SpscProducer {
    pub fn push_slice(&mut self, samples: &[f32]) -> usize {
        if samples.is_empty() {
            return 0;
        }
        let free = self.inner.slots();
        let to_write = samples.len().min(free);
        let lost = samples.len() - to_write;
        if lost > 0 {
            self.dropped.fetch_add(lost as u64, Ordering::Relaxed);
        }
        if to_write == 0 {
            return 0;
        }
        match self.inner.write_chunk_uninit(to_write) {
            Ok(chunk) => chunk.fill_from_iter(samples[..to_write].iter().copied()),
            Err(_) => {
                self.dropped.fetch_add(to_write as u64, Ordering::Relaxed);
                0
            }
        }
    }

    pub fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }
}

impl SpscConsumer {
    pub fn drain_into(&mut self, out: &mut Vec<f32>) -> usize {
        let avail = self.inner.slots();
        if avail == 0 {
            return 0;
        }
        match self.inner.read_chunk(avail) {
            Ok(chunk) => {
                let (first, second) = chunk.as_slices();
                let total = first.len() + second.len();
                out.reserve(total);
                out.extend_from_slice(first);
                out.extend_from_slice(second);
                chunk.commit_all();
                total
            }
            Err(_) => 0,
        }
    }

    pub fn available(&self) -> usize {
        self.inner.slots()
    }

    pub fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;
    use std::time::{Duration, Instant};

    #[test]
    fn drop_oldest_overwrites_oldest_samples_and_counts_drops() {
        let mut ring = AudioRingBuffer::new(3);
        assert_eq!(ring.overflow_policy(), OverflowPolicy::DropOldest);

        let written = ring.push(&[1.0, 2.0, 3.0, 4.0, 5.0]).expect("push");
        assert_eq!(written, 3);
        assert_eq!(ring.len(), 3);
        assert_eq!(ring.dropped(), 2);

        let mut out = Vec::new();
        let drained = ring.drain(&mut out).expect("drain");
        assert_eq!(drained, 3);
        assert_eq!(out, vec![3.0, 4.0, 5.0]);
        assert!(ring.is_empty());
    }

    #[test]
    fn drop_oldest_preserves_fifo_order_across_multiple_wraps() {
        let mut ring = AudioRingBuffer::with_policy(4, OverflowPolicy::DropOldest);
        ring.push(&[1.0, 2.0, 3.0]).expect("push 1");
        ring.push(&[4.0, 5.0]).expect("push 2");
        assert_eq!(ring.dropped(), 1);

        let mut out = vec![99.0];
        let n = ring.drain(&mut out).expect("drain 1");
        assert_eq!(n, 4);
        assert_eq!(out, vec![99.0, 2.0, 3.0, 4.0, 5.0]);

        ring.push(&[6.0, 7.0]).expect("push 3");
        ring.push(&[8.0, 9.0, 10.0]).expect("push 4");
        assert_eq!(ring.dropped(), 2);

        out.clear();
        let n2 = ring.drain(&mut out).expect("drain 2");
        assert_eq!(n2, 4);
        assert_eq!(out, vec![7.0, 8.0, 9.0, 10.0]);
    }

    #[test]
    fn drop_newest_keeps_oldest_unread_and_counts_dropped_new_samples() {
        let mut ring = AudioRingBuffer::with_policy(3, OverflowPolicy::DropNewest);
        assert_eq!(ring.push(&[1.0, 2.0]).expect("push 1"), 2);
        assert_eq!(ring.push(&[3.0, 4.0, 5.0]).expect("push 2"), 1);
        assert_eq!(ring.dropped(), 2);

        let mut out = Vec::new();
        assert_eq!(ring.drain(&mut out).expect("drain"), 3);
        assert_eq!(out, vec![1.0, 2.0, 3.0]);
    }

    #[test]
    fn drain_returns_samples_exactly_once() {
        let mut ring = AudioRingBuffer::new(4);
        ring.push(&[10.0, 20.0]).expect("push");

        let mut out = Vec::new();
        assert_eq!(ring.drain(&mut out).expect("drain 1"), 2);
        assert_eq!(out, vec![10.0, 20.0]);

        assert_eq!(ring.drain(&mut out).expect("drain 2"), 0);
        assert_eq!(out, vec![10.0, 20.0]);
    }

    #[test]
    fn zero_capacity_ring_never_panics_and_tracks_drops() {
        let mut ring = AudioRingBuffer::new(0);
        assert_eq!(ring.capacity(), 0);
        assert_eq!(ring.push(&[1.0, 2.0]).expect("push"), 0);
        assert_eq!(ring.dropped(), 2);
        assert!(ring.is_empty());

        let mut out = Vec::new();
        assert_eq!(ring.drain(&mut out).expect("drain"), 0);
        assert!(out.is_empty());
    }

    #[test]
    fn spsc_overflow_drops_newest_by_stated_rule() {
        let (mut tx, mut rx) = spsc_ring(4);
        assert_eq!(tx.push_slice(&[1.0, 2.0, 3.0]), 3);
        assert_eq!(tx.push_slice(&[4.0, 5.0, 6.0]), 1);
        assert_eq!(tx.dropped(), 2);
        assert_eq!(rx.dropped(), 2);

        let mut out = Vec::new();
        assert_eq!(rx.drain_into(&mut out), 4);
        assert_eq!(out, vec![1.0, 2.0, 3.0, 4.0]);
        assert_eq!(rx.drain_into(&mut out), 0);
    }

    #[test]
    fn spsc_cross_thread_fifo_preserves_order() {
        const TOTAL: usize = 65_536;
        let (mut tx, mut rx) = spsc_ring(4_096);
        let deadline = Instant::now() + Duration::from_secs(5);

        let producer = thread::spawn(move || {
            let mut next = 0usize;
            let mut chunk = [0.0f32; 256];
            while next < TOTAL {
                let n = (TOTAL - next).min(chunk.len());
                for (i, slot) in chunk[..n].iter_mut().enumerate() {
                    *slot = (next + i) as f32;
                }
                let mut offset = 0;
                while offset < n {
                    assert!(Instant::now() < deadline, "producer stalled on SPSC ring");
                    let pushed = tx.push_slice(&chunk[offset..n]);
                    if pushed == 0 {
                        thread::yield_now();
                    } else {
                        offset += pushed;
                    }
                }
                next += n;
            }
        });

        let mut received = Vec::with_capacity(TOTAL);
        while received.len() < TOTAL {
            assert!(Instant::now() < deadline, "consumer stalled on SPSC ring");
            if rx.drain_into(&mut received) == 0 {
                thread::yield_now();
            }
        }
        producer.join().expect("producer thread");

        assert_eq!(received.len(), TOTAL);
        for (idx, &val) in received.iter().enumerate() {
            assert_eq!(val, idx as f32, "sample mismatch at index {idx}");
        }
    }
}
