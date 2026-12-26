use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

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
