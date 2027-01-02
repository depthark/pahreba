//! Writes the TypeScript types of the gateway messages for `packages/protocol`. Run it through
//! `bun run protocol:generate`, which sets the folder and `u64` as `number`.

use stayput_contracts::gateway::{FromGateway, ToGateway};
use ts_rs::{Config, TS};

#[test]
fn typescript_types_are_written() -> Result<(), ts_rs::ExportError> {
    // The two ends of the socket reach every other type of the protocol.
    let config = Config::from_env();
    ToGateway::export_all(&config)?;
    FromGateway::export_all(&config)
}
