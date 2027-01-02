//! Attacks, benign twins and the fake servers they run against. Never part of a release binary.
//!
//! The format of the attack files is described in `evals/README.md`.
#![forbid(unsafe_code)]

pub mod bench;
pub mod canary;
pub mod case;
pub mod control;
pub mod fake_server;
pub mod protected;
pub mod report;
pub mod sink;
pub mod tools;
pub mod world;
