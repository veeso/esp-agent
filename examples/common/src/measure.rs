//! Heap, allocation, and stack measurements for the baseline firmware.
//!
//! The module exists only with the `measure` feature. The feature turns on the allocation
//! hooks and the heap statistics of `esp-alloc`, which cost a little time on every
//! allocation, so ordinary examples do not pay for them.

use core::sync::atomic::{AtomicUsize, Ordering};

use esp_alloc::export::enumset::EnumSet;
use esp_alloc::{EspHeap, MemoryCapability};

/// Value that [`paint_stack`] writes to every free word of the stack.
const PAINT: u32 = 0xA5A5_A5A5;

/// Bytes below the stack pointer that [`paint_stack`] leaves alone, so no live frame, and no
/// frame of an interrupt that fires meanwhile, is overwritten.
const MARGIN: usize = 512;

/// Heap allocations since boot.
static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

/// Hook that `esp-alloc` calls after every successful allocation.
///
/// The count is a relaxed load and a relaxed store, because the ESP32-S2, ESP32-C2 and
/// ESP32-C3 have no atomic read-modify-write. The firmware allocates from one core and never
/// in an interrupt, so no increment is lost.
#[unsafe(no_mangle)]
fn _esp_alloc_alloc(_heap: &EspHeap, _caps: EnumSet<MemoryCapability>, _ptr: usize, _size: usize) {
    ALLOCATIONS.store(ALLOCATIONS.load(Ordering::Relaxed) + 1, Ordering::Relaxed);
}

/// Hook that `esp-alloc` calls after every deallocation. Deallocations are not counted.
#[unsafe(no_mangle)]
fn _esp_alloc_dealloc(_heap: &EspHeap, _ptr: usize, _size: usize) {}

unsafe extern "C" {
    /// Lowest address of the main stack, which grows down towards it.
    static _stack_end: u8;
    /// Address just above the highest word of the main stack.
    static _stack_start: u8;
    /// Word that esp-hal places just above `_stack_end` to detect overflows.
    static __stack_chk_guard: u32;
}

/// Returns the number of heap allocations since boot.
pub fn allocations() -> usize {
    ALLOCATIONS.load(Ordering::Relaxed)
}

/// Returns the bytes currently allocated from the heap.
pub fn heap_used() -> usize {
    esp_alloc::HEAP.used()
}

/// Returns the highest number of bytes allocated at once since boot.
pub fn heap_peak() -> usize {
    esp_alloc::HEAP.stats().max_usage
}

/// Returns the total size of the heap in bytes.
pub fn heap_size() -> usize {
    esp_alloc::HEAP.stats().size
}

fn stack_top() -> usize {
    (&raw const _stack_start).addr()
}

fn stack_bottom() -> usize {
    (&raw const _stack_end).addr()
}

/// First word that [`paint_stack`] may paint: the one above the guard word.
fn paint_start() -> usize {
    (&raw const __stack_chk_guard).addr() + size_of::<u32>()
}

/// Returns the size of the main stack in bytes.
pub fn stack_size() -> usize {
    stack_top() - stack_bottom()
}

/// Fills the unused part of the main stack with a known pattern, so [`stack_used`] can find
/// how deep the stack grew afterwards.
///
/// Call it once, right after the board is initialized and before the workload runs. It
/// paints the words from just above the stack guard up to [`MARGIN`] bytes below the
/// frame of this function, which is the current top of the stack.
#[inline(never)]
pub fn paint_stack() {
    // Inline assembly is unstable on Xtensa, so a local variable stands in for the stack
    // pointer: it lives in this frame, which is never below the stack pointer.
    let marker = 0u8;
    let stack_pointer = core::hint::black_box(&raw const marker).addr();
    let end = (stack_pointer - MARGIN) & !(size_of::<u32>() - 1);
    critical_section::with(|_| {
        for address in (paint_start()..end).step_by(size_of::<u32>()) {
            // SAFETY: the address is word aligned and lies between the stack guard word,
            // which the range starts above, and a margin below the stack pointer. No live
            // frame sits below the stack pointer, and no interrupt can push one while the
            // critical section is held.
            unsafe { core::ptr::write_volatile(address as *mut u32, PAINT) };
        }
    });
}

/// Returns how many bytes of the main stack were used since [`paint_stack`], at the deepest
/// point.
pub fn stack_used() -> usize {
    let mut address = paint_start();
    // SAFETY: every address read lies between the stack guard word and the stack top, inside
    // the main stack, and is word aligned. The loop stops at the first word that is not paint,
    // and the words just below the stack top always hold live frames.
    while address < stack_top()
        && unsafe { core::ptr::read_volatile(address as *const u32) } == PAINT
    {
        address += size_of::<u32>();
    }
    stack_top() - address
}
