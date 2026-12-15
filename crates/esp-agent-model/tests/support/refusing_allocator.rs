//! An allocator that can refuse allocations on the calling thread.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    /// How many more allocations the current thread may make, or `None` for no limit.
    static ALLOWED: Cell<Option<usize>> = const { Cell::new(None) };
}

/// The system allocator, refusing the allocations of a thread that used up its allowance.
struct RefusingAllocator;

fn refuse() -> bool {
    // The slot is gone while a thread shuts down; allocations are then never refused.
    ALLOWED
        .try_with(|allowed| match allowed.get() {
            None => false,
            Some(0) => true,
            Some(left) => {
                allowed.set(Some(left - 1));
                false
            }
        })
        .unwrap_or(false)
}

// SAFETY: every method either returns null, which `GlobalAlloc` allows to report failure and
// which leaves an existing block untouched, or forwards its arguments unchanged to `System`,
// which upholds the contract. The allowance is a thread-local `Cell`, which never allocates.
unsafe impl GlobalAlloc for RefusingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if refuse() {
            return core::ptr::null_mut();
        }
        // SAFETY: the caller upholds the `GlobalAlloc::alloc` contract for `layout`.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if refuse() {
            return core::ptr::null_mut();
        }
        // SAFETY: the caller upholds the `GlobalAlloc::alloc_zeroed` contract for `layout`.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if refuse() {
            return core::ptr::null_mut();
        }
        // SAFETY: the caller upholds the `GlobalAlloc::realloc` contract for `ptr`, `layout`
        // and `new_size`, and `ptr` came from this allocator, which forwards to `System`.
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: the caller upholds the `GlobalAlloc::dealloc` contract, and `ptr` came from
        // this allocator, which forwards to `System`.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: RefusingAllocator = RefusingAllocator;

/// Runs an operation with at most `allowed` successful allocations on this thread.
pub fn with_allowance<T>(allowed: usize, operation: impl FnOnce() -> T) -> T {
    struct Reset;

    impl Drop for Reset {
        fn drop(&mut self) {
            ALLOWED.set(None);
        }
    }

    ALLOWED.set(Some(allowed));
    let _reset = Reset;
    operation()
}
