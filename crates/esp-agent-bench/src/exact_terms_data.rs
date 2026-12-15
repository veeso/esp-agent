//! Texts and queries shared by the exact-term benchmark and the pinned retrieval cases.

/// Three error codes with conflicting causes and three passages that differ in a number or unit.
pub const EXACT_CORPUS: [&str; 6] = [
    "Error E41 indicates a motor communication failure. Inspect the wiring.",
    "Error E42 indicates excessive motor temperature. Allow the motor to cool before restarting.",
    "Error E43 indicates excessive water temperature. Check the heating element.",
    "Connect the display data line to GPIO 21.",
    "Connect the display clock line to GPIO 22.",
    "Replace the bearing when vibration rises above 7 mm/s.",
];

/// Queries that exercise those passages, in pinned test order.
pub const EXACT_QUERIES: [&str; 4] = [
    "error E42",
    "What does E41 mean?",
    "what is on GPIO 22",
    "The engine is getting too hot",
];
