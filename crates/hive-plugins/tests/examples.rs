//! Hive's example plugins with code as Hive runs them (31.2l): each built for `wasm32-wasip2`,
//! checked as a plugin folder, and loaded by `hive-plugins` through the service's side.
//!
//! A test target of its own, run only with the feature `examples` and after the examples'
//! build (CI's `rust` job; Q14, the target only where an example is built):
//!
//! ```sh
//! cargo build -p docker --target wasm32-wasip2
//! cargo test -p hive-plugins --features examples --test examples
//! ```

#[cfg(test)]
#[path = "examples/docker.rs"]
mod docker;

/// Writes the fake programs tests run (R31.1.1).
#[cfg(unix)]
#[cfg(test)]
#[path = "../../hive/tests/support/program.rs"]
mod program;
