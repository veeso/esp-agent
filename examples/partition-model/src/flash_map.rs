//! Maps a region of flash into the data bus of the ESP32-S3, so it reads like memory.

use esp_hal::peripherals::MMU_TABLE;

/// Bytes in one page of the flash MMU, which is also the alignment of a mapped region.
const PAGE_SIZE: u32 = 0x1_0000;

/// First address of the data bus window that external memory is mapped into.
const DATA_BUS_BASE: u32 = 0x3C00_0000;

/// The `ext_ram` argument of the ROM mapping call that selects flash instead of PSRAM.
const ACCESS_FLASH: u32 = 0;

unsafe extern "C" {
    fn Cache_Suspend_DCache();

    fn Cache_Resume_DCache(param: u32);

    /// Maps `num` pages of `ext_ram` memory at `paddr` to `vaddr` on the data bus.
    ///
    /// `psize` is the page size in KiB, `fixed` is 0 for consecutive physical pages.
    fn Cache_Dbus_MMU_Set(
        ext_ram: u32,
        vaddr: u32,
        paddr: u32,
        psize: u32,
        num: u32,
        fixed: u32,
    ) -> i32;

    fn Cache_Invalidate_Addr(addr: u32, size: u32);
}

/// Maps `len` bytes of flash from `offset` into the address space and returns them.
///
/// The region is placed after the last flash page that the firmware image uses, the same
/// way `esp-hal` places PSRAM. Bytes read through the returned slice go through the data
/// cache, so they need no copy into RAM.
///
/// # Panics
///
/// Panics when `offset` is not a multiple of 64 KiB, when the region does not fit in the
/// pages after the firmware image, or when the ROM refuses the mapping.
///
/// # Safety
///
/// - Call it at most once: a second call would map the next pages and leave the first
///   slice valid, but the demo never needs it, and a caller that mixes it with other
///   mappings must account for the pages itself.
/// - The mapped region must never be written or erased while the program runs, because a
///   cached read would then return stale bytes.
/// - Nothing else may map the virtual range that follows the firmware image. The demo does
///   not enable PSRAM, which `esp-hal` maps into the same range.
#[esp_hal::ram]
pub unsafe fn map_flash(offset: u32, len: u32) -> &'static [u8] {
    assert!(
        offset.is_multiple_of(PAGE_SIZE),
        "the partition offset must be a multiple of 64 KiB to be mapped"
    );
    let pages = len.div_ceil(PAGE_SIZE);

    // The firmware image maps its own pages from entry 0. Find the last one in use, skipping
    // the final entry, which the bootloader uses to reach flash.
    let entries = MMU_TABLE::regs().entry_iter().count();
    let used = (0..entries - 1)
        .rev()
        .find(|&entry| !MMU_TABLE::regs().entry(entry).read().invalid().bit())
        .map_or(0, |entry| entry + 1);
    assert!(
        pages as usize <= entries - 1 - used,
        "the partition does not fit in the free MMU pages"
    );
    let vaddr = DATA_BUS_BASE + PAGE_SIZE * used as u32;

    // While the data cache is suspended nothing may read flash, so only ROM code runs here.
    // SAFETY: the ROM functions only touch the cache and the MMU, and the arguments describe
    // free entries (checked above) and a page-aligned flash offset.
    let result = unsafe {
        Cache_Suspend_DCache();
        let result = Cache_Dbus_MMU_Set(ACCESS_FLASH, vaddr, offset, 64, pages, 0);
        Cache_Resume_DCache(0);
        result
    };
    // Panic after the cache is back, since the panic handler reads flash.
    assert!(
        result == 0,
        "mapping the partition into the data bus failed"
    );

    // SAFETY: the range was just mapped and nothing cached it before.
    unsafe {
        Cache_Invalidate_Addr(vaddr, pages * PAGE_SIZE);
        core::slice::from_raw_parts(vaddr as *const u8, len as usize)
    }
}
