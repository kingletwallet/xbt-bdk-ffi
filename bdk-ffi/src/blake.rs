//! BLAKE2b fork helpers: decoding a raw block header with the fork's rust-bitcoin, so an
//! app can check which chain an Electrum server is on. BDK itself never validates headers.

use crate::bitcoin::BlockHash;

use std::sync::Arc;

/// A raw block header decoded by the fork's rust-bitcoin.
#[derive(uniffi::Record)]
pub struct DecodedHeader {
    /// The block id: SHA256d for an 80 byte header, BLAKE2b for an extended 164 byte one.
    pub block_hash: Arc<BlockHash>,
    /// Serialized size in bytes (80 or 164).
    pub size: u32,
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
#[uniffi::export(Debug, Display)]
pub enum HeaderDecodeError {
    #[error("not a block header: {error_message}")]
    Decode { error_message: String },

    #[error("header breaks the BLAKE2b fork rules at this height: {error_message}")]
    Form { error_message: String },
}

/// Decodes `raw` as a block header and checks it against the BLAKE2b fork's form rules for
/// mainnet at `height` (Knots' bad-header-height, bad-version-blake2b and related checks).
#[uniffi::export]
pub fn decode_header(raw: Vec<u8>, height: u32) -> Result<DecodedHeader, HeaderDecodeError> {
    use bdk_wallet::bitcoin::block::Header;
    use bdk_wallet::bitcoin::consensus::encode::deserialize;
    use bdk_wallet::bitcoin::consensus::Params;

    // `deserialize` requires every byte to be consumed, so trailing data is rejected too.
    let header: Header = deserialize(&raw)
        .map_err(|e| HeaderDecodeError::Decode { error_message: e.to_string() })?;
    header
        .validate_form_at_height(height, Params::MAINNET)
        .map_err(|e| HeaderDecodeError::Form { error_message: e.to_string() })?;
    Ok(DecodedHeader {
        block_hash: Arc::new(BlockHash(header.block_hash())),
        size: header.size() as u32,
    })
}
