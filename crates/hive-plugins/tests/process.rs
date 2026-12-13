//! `hive-plugins` as the service runs it (31.2f), with hostile components written in WAT
//! (`support/components.rs`): one that hangs, grows, traps or floods; and the suite of hostile
//! plugins (31.2m, `process/hostile.rs`).

#[cfg(test)]
#[path = "support/components.rs"]
mod components;

#[cfg(test)]
#[path = "process/binary.rs"]
mod binary;

#[cfg(test)]
#[path = "process/hostile.rs"]
mod hostile;

/// Writes the fake programs tests run (R31.1.1).
#[cfg(unix)]
#[cfg(test)]
#[path = "../../hive/tests/support/program.rs"]
mod program;
