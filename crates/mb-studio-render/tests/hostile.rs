// SPDX-License-Identifier: AGPL-3.0-or-later
//! The schema step and the rules on hostile documents: at most
//! `MAX_ERRORS` errors, time in proportion to the input, and memory beyond
//! the parsed value bounded by a small multiple of the input. A counting
//! allocator measures the memory; this file is its own test binary so that
//! nothing else allocates meanwhile, and it has one test so that its cases
//! run one at a time.

#![cfg(feature = "model")]

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use mb_studio_render::model::{
    Container, DocumentLimits, MAX_ERRORS, check_schema, parse_document_json, validate_value,
};

mod support {
    pub mod hostile;
}

struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

// SAFETY: forwards every call to the system allocator unchanged, and only
// counts the bytes.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller's contract is the system allocator's.
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            let live = LIVE.fetch_add(layout.size(), Ordering::Relaxed) + layout.size();
            PEAK.fetch_max(live, Ordering::Relaxed);
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: as for `alloc`.
        unsafe { System.dealloc(pointer, layout) };
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: as for `alloc`.
        let moved = unsafe { System.realloc(pointer, layout, new_size) };
        if !moved.is_null() {
            if new_size >= layout.size() {
                let grown = new_size - layout.size();
                let live = LIVE.fetch_add(grown, Ordering::Relaxed) + grown;
                PEAK.fetch_max(live, Ordering::Relaxed);
            } else {
                LIVE.fetch_sub(layout.size() - new_size, Ordering::Relaxed);
            }
        }
        moved
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// Runs `step` and returns its result, its time, and the most memory it held
/// at once beyond what was live before it.
fn measure<T>(step: impl FnOnce() -> T) -> (T, Duration, usize) {
    let before = LIVE.load(Ordering::Relaxed);
    PEAK.store(before, Ordering::Relaxed);
    let start = Instant::now();
    let result = step();
    let elapsed = start.elapsed();
    (result, elapsed, PEAK.load(Ordering::Relaxed) - before)
}

/// About 2 MB per document: enough for a checker that collects an error per
/// item to need hundreds of megabytes (`jsonschema` 0.33 took 9.3 GB on
/// 16 MiB), small enough for a debug build.
const SIZE: usize = 2_000_000;

#[test]
fn hostile_documents_cost_time_and_memory_in_proportion() {
    let limits = DocumentLimits::default();
    for (name, bytes) in support::hostile::documents(SIZE) {
        let before = LIVE.load(Ordering::Relaxed);
        let value = parse_document_json(&bytes).unwrap_or_else(|error| panic!("{name}: {error}"));
        let parsed = LIVE.load(Ordering::Relaxed) - before;

        // The schema step alone: at most two bytes per input byte.
        let (errors, elapsed, extra) = measure(|| check_schema(&value));
        eprintln!(
            "{name}: {} bytes, schema step {} errors, {elapsed:?}, {extra} bytes",
            bytes.len(),
            errors.len()
        );
        assert!(errors.len() <= MAX_ERRORS, "{name}");
        assert!(
            extra <= 2 * bytes.len() + (1 << 20),
            "{name}: the schema step held {extra} bytes for {} input bytes",
            bytes.len()
        );
        assert!(elapsed < Duration::from_secs(30), "{name}: {elapsed:?}");

        // The whole of validate after parsing, rules included. A document
        // the schema accepts is deserialised into the model types: about
        // one more copy of the parsed value (epic E2 bounds the value).
        let (result, elapsed, extra) = measure(|| validate_value(value, Container::Flat, &limits));
        let errors = result.err().unwrap_or_default();
        eprintln!(
            "{name}: parsed value {parsed} bytes, validate_value {} errors, {elapsed:?}, {extra} bytes",
            errors.len()
        );
        assert!(errors.len() <= MAX_ERRORS, "{name}");
        assert!(
            extra <= parsed + 2 * bytes.len() + (1 << 20),
            "{name}: validate_value held {extra} bytes beside a parsed value of {parsed}"
        );
        assert!(elapsed < Duration::from_secs(60), "{name}: {elapsed:?}");
    }
}
