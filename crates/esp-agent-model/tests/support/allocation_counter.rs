use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    #[cfg(test)]
    static LARGEST: Cell<usize> = const { Cell::new(0) };
    /// Heap allocations made by the current thread, so parallel tests do not disturb each other.
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
    /// Heap bytes in use right now on the current thread, relative to the thread's start.
    static LIVE: Cell<isize> = const { Cell::new(0) };
    /// The highest value `LIVE` reached since the last reset.
    static PEAK: Cell<isize> = const { Cell::new(0) };
}

/// The system allocator, counting every allocation made through it on the calling thread.
struct CountingAllocator;

/// Moves the live byte count by `delta` and raises the peak when it passes it.
fn track_live(delta: isize) {
    let _ = LIVE.try_with(|live| {
        let now = live.get() + delta;
        live.set(now);
        let _ = PEAK.try_with(|peak| peak.set(peak.get().max(now)));
    });
}

fn count_allocation(_size: usize) {
    #[cfg(test)]
    let _ = LARGEST.try_with(|largest| largest.set(largest.get().max(_size)));
    // The slot is gone while a thread shuts down; allocations then go uncounted.
    let _ = ALLOCATIONS.try_with(|count| count.set(count.get() + 1));
}

// SAFETY: every method forwards its arguments unchanged to `System`, which upholds the
// `GlobalAlloc` contract. The counter only touches a thread-local `Cell`, which never allocates.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count_allocation(layout.size());
        track_live(layout.size() as isize);
        // SAFETY: the caller upholds the `GlobalAlloc::alloc` contract for `layout`.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count_allocation(layout.size());
        track_live(layout.size() as isize);
        // SAFETY: the caller upholds the `GlobalAlloc::alloc_zeroed` contract for `layout`.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        count_allocation(new_size);
        track_live(new_size as isize - layout.size() as isize);
        // SAFETY: the caller upholds the `GlobalAlloc::realloc` contract for `ptr`, `layout`
        // and `new_size`, and `ptr` came from this allocator, which forwards to `System`.
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        track_live(-(layout.size() as isize));
        // SAFETY: the caller upholds the `GlobalAlloc::dealloc` contract, and `ptr` came from
        // this allocator, which forwards to `System`.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

/// Returns how many heap allocations `f` made on the calling thread.
pub(crate) fn allocations_during(f: impl FnOnce()) -> usize {
    let before = ALLOCATIONS.with(Cell::get);
    f();
    ALLOCATIONS.with(Cell::get) - before
}

/// Returns the most heap bytes `f` held at once above what the thread held when it started.
#[allow(
    dead_code,
    reason = "only the baseline report measures peaks, and the test crates include this file too"
)]
pub(crate) fn peak_heap_during(f: impl FnOnce()) -> usize {
    let start = LIVE.with(Cell::get);
    PEAK.with(|peak| peak.set(start));
    f();
    usize::try_from(PEAK.with(Cell::get) - start).unwrap_or(0)
}

/// Returns the largest single allocation requested by `f` on the calling thread.
#[cfg(test)]
pub(crate) fn largest_allocation_during(f: impl FnOnce()) -> usize {
    LARGEST.with(|largest| largest.set(0));
    f();
    LARGEST.with(Cell::get)
}

/// Returns the net change in live heap bytes on the calling thread.
#[cfg(test)]
#[allow(
    dead_code,
    reason = "only the corpus packer checks for retained heap bytes"
)]
pub(crate) fn retained_heap_during(f: impl FnOnce()) -> isize {
    let before = LIVE.with(Cell::get);
    f();
    LIVE.with(Cell::get) - before
}

#[test]
fn counter_sees_allocations() {
    assert_eq!(
        largest_allocation_during(|| drop(std::hint::black_box(vec![1u8; 16]))),
        16
    );
    assert_eq!(
        allocations_during(|| drop(std::hint::black_box(vec![1u8; 16]))),
        1
    );
}
