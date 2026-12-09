//! `hive-plugins` as the service runs it (31.2f), with hostile components written in WAT
//! (`support/components.rs`): one that hangs, grows, traps or floods.

#[cfg(test)]
#[path = "support/components.rs"]
mod components;

#[cfg(test)]
#[path = "process/binary.rs"]
mod binary;
