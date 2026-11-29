mod bitcoin;
mod blake;
mod descriptor;
mod electrum;
mod error;
#[cfg(feature = "esplora")]
mod esplora;
mod keys;
#[cfg(feature = "kyoto")]
mod kyoto;
mod macros;
mod signer;
mod store;
mod tx_builder;
mod types;
mod wallet;

#[cfg(test)]
mod tests;

#[cfg(feature = "kyoto")]
use crate::bitcoin::FeeRate;
use crate::bitcoin::OutPoint;

uniffi::setup_scaffolding!("bdk");
