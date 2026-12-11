//! The device sentences the search examples index and the number of matches they print.

/// Number of closest sentences printed for each query.
pub const TOP_K: usize = 3;

/// Sentences the console searches. Each one is embedded once at startup.
///
/// It holds one or two sentences per embedded area: industrial maintenance, smart home,
/// device configuration, robotics, and edge diagnostics.
pub const CORPUS: [&str; 8] = [
    "The pump motor stops when the bearing temperature exceeds 90 degrees Celsius.",
    "Replace the pump bearing when vibration rises above 7 millimeters per second.",
    "The thermostat lowers the heating to 17 degrees at night.",
    "Connect the display data line to GPIO 21 and the clock line to GPIO 22.",
    "Enter the Wi-Fi network name and password in the provisioning menu.",
    "After an emergency stop, the robot arm returns slowly to its home position.",
    "A watchdog reset in the log means the main task stopped responding.",
    "After a crash, the firmware saves a core dump to flash for later analysis.",
];
