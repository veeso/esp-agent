//! Chip and serial setup shared by the firmware binaries.

use esp_hal::Blocking;
use esp_hal::clock::CpuClock;
use esp_hal::delay::Delay;
use esp_hal::peripherals::FLASH;
use esp_hal::uart::{Config as UartConfig, Uart, UartRx};
#[cfg(feature = "usb-serial-jtag")]
use esp_hal::usb::usb_serial_jtag::{Config as UsbConfig, UsbSerialJtag, UsbSerialJtagRx};

use crate::console::{Event, LineEditor, SubmittedLine};
use crate::output;

/// Text printed before the user types a line.
pub const PROMPT: &str = "> ";

/// Pause between polls of the serial ports when no byte is waiting.
const POLL_INTERVAL_US: u32 = 500;

/// Every serial input the console listens on.
///
/// The user may type on UART0 or, on a chip that has one, on the USB Serial/JTAG port, so
/// input is accepted from both, and [`print!`](crate::print) writes replies to both. The
/// ESP32, ESP32-S2 and ESP32-C2 have no USB Serial/JTAG port and use UART0 alone.
pub struct SerialInput<'d> {
    #[cfg(feature = "usb-serial-jtag")]
    usb: UsbSerialJtagRx<'d, Blocking>,
    uart: UartRx<'d, Blocking>,
    delay: Delay,
}

/// Initializes the chip at its maximum clock, the heap, the serial ports, and the logger.
///
/// Call it once, first thing in the entry point of a binary: it takes the peripherals and
/// registers the global heap.
pub fn init_serial() -> SerialInput<'static> {
    init_board().0
}

/// Does what [`init_serial`] does and also hands out the flash peripheral, for binaries that
/// read the partition table.
///
/// Call it once, first thing in the entry point of a binary, instead of [`init_serial`].
pub fn init_board() -> (SerialInput<'static>, FLASH<'static>) {
    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);
    let flash = peripherals.FLASH;

    #[cfg(feature = "esp32s3")]
    {
        // The following pins are used to bootstrap the chip. They are available
        // for use, but check the datasheet of the module for more information on them.
        // - GPIO0
        // - GPIO3
        // - GPIO45
        // - GPIO46
        // These GPIO pins are in use by some feature of the module and should not be used.
        let _gpio33 = peripherals.GPIO33;
        let _gpio34 = peripherals.GPIO34;
        let _gpio35 = peripherals.GPIO35;
        let _gpio36 = peripherals.GPIO36;
        let _gpio37 = peripherals.GPIO37;
    }

    // The reclaimed RAM of the ESP32-S3 holds at most 65552 bytes, so a second region in the
    // main RAM brings the heap to the same size as on the other chips.
    //
    // The `large-heap` feature gives the ESP32-S3 a 204,800-byte heap (200 KiB) for the
    // `compare` build of `packed-corpus`, which builds a whole corpus in memory. Other builds
    // keep the 73,744-byte heap that their documented measurements use.
    #[cfg(all(feature = "esp32s3", not(feature = "large-heap")))]
    {
        esp_alloc::heap_allocator!(#[esp_hal::ram(reclaimed)] size: 65552);
        esp_alloc::heap_allocator!(size: 8192);
    }
    #[cfg(all(feature = "esp32s3", feature = "large-heap"))]
    {
        esp_alloc::heap_allocator!(#[esp_hal::ram(reclaimed)] size: 65552);
        esp_alloc::heap_allocator!(size: 139248);
    }
    #[cfg(not(feature = "esp32s3"))]
    esp_alloc::heap_allocator!(size: 73744);

    // Each chip routes U0TXD and U0RXD to its own default pins.
    #[cfg(feature = "esp32")]
    let (uart_tx, uart_rx) = (peripherals.GPIO1, peripherals.GPIO3);
    #[cfg(feature = "esp32c2")]
    let (uart_tx, uart_rx) = (peripherals.GPIO20, peripherals.GPIO19);
    #[cfg(feature = "esp32c3")]
    let (uart_tx, uart_rx) = (peripherals.GPIO21, peripherals.GPIO20);
    #[cfg(feature = "esp32c5")]
    let (uart_tx, uart_rx) = (peripherals.GPIO11, peripherals.GPIO12);
    #[cfg(feature = "esp32c6")]
    let (uart_tx, uart_rx) = (peripherals.GPIO16, peripherals.GPIO17);
    #[cfg(feature = "esp32c61")]
    let (uart_tx, uart_rx) = (peripherals.GPIO11, peripherals.GPIO10);
    #[cfg(feature = "esp32h2")]
    let (uart_tx, uart_rx) = (peripherals.GPIO24, peripherals.GPIO23);
    #[cfg(feature = "esp32p4")]
    let (uart_tx, uart_rx) = (peripherals.GPIO37, peripherals.GPIO38);
    #[cfg(feature = "esp32s2")]
    let (uart_tx, uart_rx) = (peripherals.GPIO43, peripherals.GPIO44);
    #[cfg(feature = "esp32s3")]
    let (uart_tx, uart_rx) = (peripherals.GPIO43, peripherals.GPIO44);
    #[cfg(feature = "esp32s31")]
    let (uart_tx, uart_rx) = (peripherals.GPIO58, peripherals.GPIO59);
    let (uart_rx, uart_tx) = Uart::new(peripherals.UART0, UartConfig::default())
        .expect("the default UART configuration is valid")
        .with_tx(uart_tx)
        .with_rx(uart_rx)
        .split();

    // The D+ and D- pins of the PHY that the USB Serial/JTAG controller uses by default.
    #[cfg(feature = "esp32c3")]
    let (usb_dp, usb_dm) = (peripherals.GPIO19, peripherals.GPIO18);
    #[cfg(feature = "esp32c5")]
    let (usb_dp, usb_dm) = (peripherals.GPIO14, peripherals.GPIO13);
    #[cfg(feature = "esp32c6")]
    let (usb_dp, usb_dm) = (peripherals.GPIO13, peripherals.GPIO12);
    #[cfg(feature = "esp32c61")]
    let (usb_dp, usb_dm) = (peripherals.GPIO13, peripherals.GPIO12);
    #[cfg(feature = "esp32h2")]
    let (usb_dp, usb_dm) = (peripherals.GPIO27, peripherals.GPIO26);
    #[cfg(feature = "esp32p4")]
    let (usb_dp, usb_dm) = (peripherals.GPIO25, peripherals.GPIO24);
    #[cfg(feature = "esp32s3")]
    let (usb_dp, usb_dm) = (peripherals.GPIO20, peripherals.GPIO19);
    #[cfg(feature = "esp32s31")]
    let (usb_dp, usb_dm) = (peripherals.GPIO34, peripherals.GPIO33);
    #[cfg(feature = "usb-serial-jtag")]
    let (usb_rx, usb_tx) =
        UsbSerialJtag::new(peripherals.USB_DEVICE, usb_dp, usb_dm, UsbConfig::default())
            .expect("USB Serial/JTAG uses the default pins")
            .split();

    #[cfg(feature = "usb-serial-jtag")]
    output::init(usb_tx, uart_tx);
    #[cfg(not(feature = "usb-serial-jtag"))]
    output::init(uart_tx);
    let input = SerialInput {
        #[cfg(feature = "usb-serial-jtag")]
        usb: usb_rx,
        uart: uart_rx,
        delay: Delay::new(),
    };
    (input, flash)
}

/// Blocks until a full line has been typed, echoing the keystrokes back to the terminal.
pub fn read_line(input: &mut SerialInput<'_>, editor: &mut LineEditor) -> SubmittedLine {
    loop {
        let Some(byte) = read_byte(input) else {
            input.delay.delay_micros(POLL_INTERVAL_US);
            continue;
        };
        match editor.push(byte) {
            Event::Ignored => {}
            Event::Echo(byte) => output::write_bytes(&[byte]),
            Event::Erase => output::write_bytes(b"\x08 \x08"),
            Event::Kill => crate::print!("\r\x1b[K{PROMPT}"),
            Event::Submit => {
                crate::println!();
                return editor.take_line();
            }
        }
    }
}

/// Returns the next received byte from any serial port, if one is waiting.
fn read_byte(input: &mut SerialInput<'_>) -> Option<u8> {
    let mut byte = [0u8; 1];
    #[cfg(feature = "usb-serial-jtag")]
    if matches!(input.usb.read_buffered(&mut byte), Ok(1)) {
        return Some(byte[0]);
    }
    if matches!(input.uart.read_buffered(&mut byte), Ok(1)) {
        return Some(byte[0]);
    }
    None
}
