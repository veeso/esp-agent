//! Console output on both serial ports, shared by [`print!`](crate::print),
//! [`println!`](crate::println), and the logger.
//!
//! The firmware cannot know which port the user reads, so every byte goes out on UART0 and on
//! the USB Serial/JTAG port. A USB port with no reading host drops the output after one short
//! timeout instead of blocking the console.

use alloc::boxed::Box;
use core::cell::RefCell;
use core::convert::Infallible;
use core::fmt::{self, Write as _};

use critical_section::Mutex;
use esp_hal::Blocking;
use esp_hal::uart::UartTx;
use esp_hal::usb::usb_serial_jtag::UsbSerialJtagTx;

/// The transmitters of both serial ports, once [`init`] has stored them.
static PORTS: Mutex<RefCell<Option<Ports>>> = Mutex::new(RefCell::new(None));

/// The transmit side of the two serial ports.
struct Ports {
    usb: UsbSerialJtagTx<'static, Blocking>,
    uart: UartTx<'static, Blocking>,
}

impl Ports {
    /// Sends `bytes` to both ports, dropping what a port refuses.
    fn write(&mut self, mut bytes: &[u8]) {
        let mut uart = bytes;
        while let Ok(written @ 1..) = self.uart.write(uart) {
            uart = &uart[written..];
        }
        while let Ok(written @ 1..) = self.usb.write(bytes) {
            bytes = &bytes[written..];
        }
    }

    /// Pushes the buffered bytes out of both ports.
    fn flush(&mut self) {
        let _ = self.uart.flush();
        let _ = self.usb.flush();
    }
}

impl fmt::Write for Ports {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.write(text.as_bytes());
        Ok(())
    }
}

/// The writer the logger owns: it forwards every record to [`PORTS`].
struct LogWriter;

impl embedded_io::ErrorType for LogWriter {
    type Error = Infallible;
}

impl embedded_io::Write for LogWriter {
    fn write(&mut self, bytes: &[u8]) -> Result<usize, Self::Error> {
        with_ports(|ports| ports.write(bytes));
        Ok(bytes.len())
    }

    fn flush(&mut self) -> Result<(), Self::Error> {
        with_ports(Ports::flush);
        Ok(())
    }
}

/// Stores the transmitters of both ports and installs the logger on them.
///
/// The logger filters records with the `ESP_LOG` environment variable at build time.
pub(crate) fn init(usb: UsbSerialJtagTx<'static, Blocking>, uart: UartTx<'static, Blocking>) {
    critical_section::with(|cs| PORTS.borrow(cs).replace(Some(Ports { usb, uart })));
    // `LogWriter` has no size, so leaking it allocates nothing.
    esp_log::init(Box::leak(Box::new(LogWriter)));
}

/// Writes `bytes` to both serial ports.
pub fn write_bytes(bytes: &[u8]) {
    with_ports(|ports| {
        ports.write(bytes);
        ports.flush();
    });
}

/// Writes formatted text to both serial ports. Use [`print!`](crate::print) instead.
#[doc(hidden)]
pub fn write_fmt(args: fmt::Arguments<'_>) {
    with_ports(|ports| {
        let _ = ports.write_fmt(args);
        ports.flush();
    });
}

/// Runs `f` on the ports, or drops the output when they are not set up or already in use,
/// as when a panic interrupts a write.
fn with_ports<F>(f: F)
where
    F: FnOnce(&mut Ports),
{
    critical_section::with(|cs| {
        if let Ok(mut ports) = PORTS.borrow(cs).try_borrow_mut()
            && let Some(ports) = ports.as_mut()
        {
            f(ports);
        }
    });
}

/// Prints to both serial ports.
#[macro_export]
macro_rules! print {
    ($($arg:tt)*) => {
        $crate::output::write_fmt(::core::format_args!($($arg)*))
    };
}

/// Prints to both serial ports, followed by a newline.
#[macro_export]
macro_rules! println {
    () => {
        $crate::output::write_bytes(b"\n")
    };
    ($($arg:tt)*) => {{
        $crate::print!($($arg)*);
        $crate::output::write_bytes(b"\n");
    }};
}
