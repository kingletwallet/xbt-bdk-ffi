use crate::bitcoin::{BlockHash, Header, Transaction, Txid};
use crate::error::ElectrumError;
use crate::types::KeychainKind;
use crate::types::Update;
use crate::types::{FullScanRequest, SyncRequest};
use crate::wallet::Wallet;

use bdk_electrum::electrum_client::HeaderNotification as BdkHeaderNotification;
use bdk_electrum::electrum_client::ServerFeaturesRes as BdkServerFeaturesRes;
use bdk_electrum::BdkElectrumClient as BdkBdkElectrumClient;
use bdk_wallet::bitcoin::OutPoint as BdkOutPoint;
use bdk_wallet::bitcoin::Transaction as BdkTransaction;
use bdk_wallet::bitcoin::Txid as BdkTxid;
use bdk_wallet::chain::spk_client::FullScanRequest as BdkFullScanRequest;
use bdk_wallet::chain::spk_client::FullScanResponse as BdkFullScanResponse;
use bdk_wallet::chain::spk_client::SyncRequest as BdkSyncRequest;
use bdk_wallet::chain::spk_client::SyncResponse as BdkSyncResponse;
use bdk_wallet::chain::{ConfirmationBlockTime, TxUpdate};
use bdk_wallet::Update as BdkUpdate;

use bdk_electrum::electrum_client::ElectrumApi;
use bdk_wallet::bitcoin::hex::{Case, DisplayHex};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::convert::TryFrom;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Wrapper around an electrum_client::ElectrumApi which includes an internal in-memory transaction
/// cache to avoid re-fetching already downloaded transactions.
///
/// The second field holds the outpoints whose `TxOut` the wallet's graph already has, filled by
/// `populate_cache_from_wallet`, so `fetch_prev_txouts` asks only for the others.
#[derive(uniffi::Object)]
pub struct ElectrumClient(
    BdkBdkElectrumClient<bdk_electrum::electrum_client::Client>,
    Mutex<HashSet<BdkOutPoint>>,
);

#[uniffi::export]
impl ElectrumClient {
    /// Creates a new bdk client from a electrum_client::ElectrumApi
    /// Optional: Set the proxy of the builder
    /// Optional: Set the timeout (in seconds) of the builder
    /// Optional: Set the retry attempts number of the builder
    /// Optional: Set whether the server's TLS certificate is validated.
    /// Optional: Pin TLS to a private CA, given as PEM text. The server certificate must then
    /// chain to this CA and match the host in `url`; the public web roots are not used and
    /// `validate_domain = false` is ignored. Requires an `ssl://` url.
    /// Optional: Pin TLS to the SHA-256 fingerprint of one certificate in the server's chain,
    /// as hex (colons and spaces allowed), e.g. from `fetch_server_certificates`. A CA in the
    /// chain becomes the only trust anchor and the host in `url` is checked; the server's own
    /// certificate is accepted as is. Cannot be combined with `ca_certificate`. Requires an
    /// `ssl://` url. A server that no longer matches fails with an error containing
    /// "matches the pinned fingerprint".
    #[uniffi::constructor(default(
        socks5 = None,
        timeout = None,
        retry = None,
        validate_domain = true,
        ca_certificate = None,
        certificate_fingerprint = None
    ))]
    pub fn new(
        url: String,
        socks5: Option<String>,
        timeout: Option<u8>,
        retry: Option<u8>,
        validate_domain: bool,
        ca_certificate: Option<String>,
        certificate_fingerprint: Option<String>,
    ) -> Result<Self, ElectrumError> {
        let mut config = bdk_electrum::electrum_client::ConfigBuilder::new();
        config = config.validate_domain(validate_domain);
        config = config.ca_certificate(ca_certificate.map(String::into_bytes));
        config = config.certificate_fingerprint(
            certificate_fingerprint
                .as_deref()
                .map(parse_fingerprint)
                .transpose()?,
        );
        if let Some(timeout) = timeout {
            config = config.timeout(Some(Duration::from_secs(timeout.into())));
        }
        if let Some(retry) = retry {
            config = config.retry(retry);
        }
        if let Some(socks5) = socks5 {
            config = config.socks5(Some(bdk_electrum::electrum_client::Socks5Config::new(
                socks5.as_str(),
            )));
        }
        let inner_client =
            bdk_electrum::electrum_client::Client::from_config(url.as_str(), config.build())?;
        let client = BdkBdkElectrumClient::new(inner_client);
        Ok(Self(client, Mutex::default()))
    }

    /// Full scan the keychain scripts specified with the blockchain (via an Electrum client) and
    /// returns updates for bdk_chain data structures.
    ///
    /// - `request`: struct with data required to perform a spk-based blockchain client
    ///   full scan, see `FullScanRequest`.
    /// - `stop_gap`: the full scan for each keychain stops after a gap of script pubkeys with no
    ///   associated transactions.
    /// - `batch_size`: specifies the max number of script pubkeys to request for in a single batch
    ///   request.
    /// - `fetch_prev_txouts`: specifies whether we want previous `TxOuts` for fee calculation. Note
    ///   that this requires additional calls to the Electrum server, but is necessary for
    ///   calculating the fee on a transaction if your wallet does not own the inputs. Methods like
    ///   `Wallet.calculate_fee` and `Wallet.calculate_fee_rate` will return a
    ///   `CalculateFeeError::MissingTxOut` error if those TxOuts are not present in the transaction
    ///   graph.
    pub fn full_scan(
        &self,
        request: Arc<FullScanRequest>,
        stop_gap: u64,
        batch_size: u64,
        fetch_prev_txouts: bool,
    ) -> Result<Arc<Update>, ElectrumError> {
        // using option and take is not ideal but the only way to take full ownership of the request
        let request: BdkFullScanRequest<KeychainKind> = request
            .0
            .lock()
            .unwrap()
            .take()
            .ok_or(ElectrumError::RequestAlreadyConsumed)?;

        let mut full_scan_result: BdkFullScanResponse<KeychainKind> =
            self.0
                .full_scan(request, stop_gap as usize, batch_size as usize, false)?;
        if fetch_prev_txouts {
            self.fetch_missing_prev_txouts(&mut full_scan_result.tx_update)?;
        }

        let update = BdkUpdate {
            last_active_indices: full_scan_result.last_active_indices,
            tx_update: full_scan_result.tx_update,
            chain: full_scan_result.chain_update,
        };

        Ok(Arc::new(Update(update)))
    }

    /// Sync a set of scripts with the blockchain (via an Electrum client) for the data specified and returns updates for bdk_chain data structures.
    ///
    /// - `request`: struct with data required to perform a spk-based blockchain client
    ///   sync, see `SyncRequest`.
    /// - `batch_size`: specifies the max number of script pubkeys to request for in a single batch
    ///   request.
    /// - `fetch_prev_txouts`: specifies whether we want previous `TxOuts` for fee calculation. Note
    ///   that this requires additional calls to the Electrum server, but is necessary for
    ///   calculating the fee on a transaction if your wallet does not own the inputs. Methods like
    ///   `Wallet.calculate_fee` and `Wallet.calculate_fee_rate` will return a
    ///   `CalculateFeeError::MissingTxOut` error if those TxOuts are not present in the transaction
    ///   graph.
    ///
    /// If the scripts to sync are unknown, such as when restoring or importing a keychain that may
    /// include scripts that have been used, use full_scan with the keychain.
    pub fn sync(
        &self,
        request: Arc<SyncRequest>,
        batch_size: u64,
        fetch_prev_txouts: bool,
    ) -> Result<Arc<Update>, ElectrumError> {
        // using option and take is not ideal but the only way to take full ownership of the request
        let request: BdkSyncRequest<(KeychainKind, u32)> = request
            .0
            .lock()
            .unwrap()
            .take()
            .ok_or(ElectrumError::RequestAlreadyConsumed)?;

        let mut sync_result: BdkSyncResponse = self.0.sync(request, batch_size as usize, false)?;
        if fetch_prev_txouts {
            self.fetch_missing_prev_txouts(&mut sync_result.tx_update)?;
        }

        let update = BdkUpdate {
            last_active_indices: BTreeMap::default(),
            tx_update: sync_result.tx_update,
            chain: sync_result.chain_update,
        };

        Ok(Arc::new(Update(update)))
    }

    /// Fills the client's transaction and anchor caches from a wallet's transaction graph, so a
    /// following `full_scan` or `sync` fetches only transactions, merkle proofs and previous
    /// `TxOut`s that are new. Without this, a new client fetches every transaction in the
    /// history again, and the parent of every input the wallet does not own, one request each.
    /// Call it on each new client, before the scan.
    pub fn populate_cache_from_wallet(&self, wallet: Arc<Wallet>) {
        let wallet = wallet.get_wallet();
        let graph = wallet.tx_graph();
        *self.1.lock().unwrap() = graph.all_txouts().map(|(outpoint, _)| outpoint).collect();
        self.0
            .populate_tx_cache(graph.full_txs().map(|node| node.tx.clone()));
        self.0.populate_anchor_cache(
            graph
                .all_anchors()
                .iter()
                .map(|(txid, anchors)| (*txid, anchors.iter().copied())),
        );
    }

    /// Broadcasts a transaction to the network.
    pub fn transaction_broadcast(&self, tx: &Transaction) -> Result<Arc<Txid>, ElectrumError> {
        let bdk_transaction: BdkTransaction = tx.into();
        self.0
            .transaction_broadcast(&bdk_transaction)
            .map_err(ElectrumError::from)
            .map(|txid| Arc::new(Txid(txid)))
    }

    /// Fetch transaction of given `Txid`.
    ///
    /// If it hits the cache it will return the cached version and avoid making the request.
    pub fn fetch_tx(&self, txid: Arc<Txid>) -> Result<Arc<Transaction>, ElectrumError> {
        let tx = self.0.fetch_tx(txid.0).map_err(ElectrumError::from)?;
        Ok(Arc::new(Transaction::from(tx.as_ref().clone())))
    }

    /// Returns the capabilities of the server.
    pub fn server_features(&self) -> Result<ServerFeaturesRes, ElectrumError> {
        let res = self
            .0
            .inner
            .server_features()
            .map_err(ElectrumError::from)?;

        ServerFeaturesRes::try_from(res)
    }

    /// Estimates the fee required in bitcoin per kilobyte to confirm a transaction in `number` blocks.
    pub fn estimate_fee(&self, number: u64) -> Result<f64, ElectrumError> {
        self.0
            .inner
            .estimate_fee(number as usize, None)
            .map_err(ElectrumError::from)
    }

    /// Gets the block header for height `height`.
    pub fn block_header(&self, height: u64) -> Result<Header, ElectrumError> {
        self.0
            .inner
            .block_header(height as usize)
            .map_err(ElectrumError::from)
            .map(Header::from)
    }

    /// Gets the serialized block header at `height`, exactly as the server sent it. Unlike
    /// `block_header`, this keeps the extended fields of a 164 byte BLAKE2b header, so it can
    /// be passed to `decode_header`.
    pub fn block_header_raw(&self, height: u64) -> Result<Vec<u8>, ElectrumError> {
        self.0
            .inner
            .block_header_raw(height as usize)
            .map_err(ElectrumError::from)
    }

    /// Subscribes to notifications for new block headers, by sending a blockchain.headers.subscribe call.
    pub fn block_headers_subscribe(&self) -> Result<HeaderNotification, ElectrumError> {
        self.0
            .inner
            .block_headers_subscribe()
            .map_err(ElectrumError::from)
            .map(HeaderNotification::from)
    }

    /// Tries to pop one queued notification for a new block header that we might have received.
    /// Returns `None` if there are no items in the queue.
    pub fn block_headers_pop(&self) -> Result<Option<HeaderNotification>, ElectrumError> {
        self.0
            .inner
            .block_headers_pop()
            .map_err(ElectrumError::from)
            .map(|notification| notification.map(HeaderNotification::from))
    }

    /// Pings the server.
    pub fn ping(&self) -> Result<(), ElectrumError> {
        self.0.inner.ping().map_err(ElectrumError::from)
    }

    /// Returns the minimum accepted fee by the server’s node in Bitcoin, not Satoshi.
    pub fn relay_fee(&self) -> Result<f64, ElectrumError> {
        self.0.inner.relay_fee().map_err(ElectrumError::from)
    }

    /// Gets the raw bytes of a transaction with txid. Returns an error if not found.
    pub fn transaction_get_raw(&self, txid: Arc<Txid>) -> Result<Vec<u8>, ElectrumError> {
        self.0
            .inner
            .transaction_get_raw(&txid.0)
            .map_err(ElectrumError::from)
    }
}

impl ElectrumClient {
    /// Parent transactions per batch request.
    const PREV_TX_BATCH: usize = 50;

    /// What `fetch_prev_txouts` does in bdk_electrum, without its cost there: it asks for the
    /// parent of every input in the update, one request at a time, and a full scan returns the
    /// whole history, so each scan fetched every parent the wallet does not own again. Here the
    /// outpoints the wallet's graph has are left out, parents in the update are read from it,
    /// and the rest come in batches. Each parent must have the txid it was asked for.
    fn fetch_missing_prev_txouts(
        &self,
        tx_update: &mut TxUpdate<ConfirmationBlockTime>,
    ) -> Result<(), bdk_electrum::electrum_client::Error> {
        let missing: BTreeSet<BdkOutPoint> = {
            let known = self.1.lock().unwrap();
            tx_update
                .txs
                .iter()
                .filter(|tx| !tx.is_coinbase())
                .flat_map(|tx| tx.input.iter().map(|input| input.previous_output))
                .filter(|outpoint| !known.contains(outpoint))
                .collect()
        };
        let mut parents: HashMap<BdkTxid, Arc<BdkTransaction>> = tx_update
            .txs
            .iter()
            .map(|tx| (tx.compute_txid(), Arc::clone(tx)))
            .collect();
        let to_fetch: Vec<BdkTxid> = missing
            .iter()
            .map(|outpoint| outpoint.txid)
            .filter(|txid| !parents.contains_key(txid))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        for txids in to_fetch.chunks(Self::PREV_TX_BATCH) {
            let fetched = self.0.inner.batch_transaction_get(txids)?;
            if fetched.len() != txids.len() {
                return Err(bdk_electrum::electrum_client::Error::Message(format!(
                    "asked for {} transactions, got {}",
                    txids.len(),
                    fetched.len()
                )));
            }
            for (txid, tx) in txids.iter().zip(fetched) {
                if tx.compute_txid() != *txid {
                    return Err(bdk_electrum::electrum_client::Error::Message(format!(
                        "asked for transaction {txid}, got {}",
                        tx.compute_txid()
                    )));
                }
                parents.insert(*txid, Arc::new(tx));
            }
        }
        for outpoint in missing {
            let txout = parents
                .get(&outpoint.txid)
                .and_then(|tx| tx.output.get(outpoint.vout as usize))
                .ok_or_else(|| {
                    bdk_electrum::electrum_client::Error::Message(format!(
                        "prevout {outpoint} does not exist"
                    ))
                })?
                .clone();
            tx_update.txouts.insert(outpoint, txout);
        }
        Ok(())
    }
}

/// Fetches the certificate chain an `ssl://` Electrum server presents, without sending it any
/// request, e.g. to show the fingerprint to compare before pinning it with
/// `ElectrumClient(certificate_fingerprint:)`.
/// Optional: Set the socks5 proxy and the timeout (in seconds).
#[uniffi::export(default(socks5 = None, timeout = None))]
pub fn fetch_server_certificates(
    url: String,
    socks5: Option<String>,
    timeout: Option<u8>,
) -> Result<ServerCertificates, ElectrumError> {
    let config = bdk_electrum::electrum_client::ConfigBuilder::new()
        .timeout(timeout.map(|t| Duration::from_secs(t.into())))
        .socks5(socks5.map(|s| bdk_electrum::electrum_client::Socks5Config::new(s.as_str())))
        .build();
    let certs = bdk_electrum::electrum_client::fetch_server_certificates(&url, &config)?;
    Ok(ServerCertificates {
        chain: certs
            .chain
            .into_iter()
            .map(|der| ServerCertificate {
                sha256: format_fingerprint(
                    &bdk_electrum::electrum_client::certificate_fingerprint(&der),
                ),
                der,
            })
            .collect(),
        publicly_trusted: certs.publicly_trusted,
    })
}

/// The certificates a server presents, see `fetch_server_certificates`.
#[derive(uniffi::Record)]
pub struct ServerCertificates {
    /// Certificates in the order the server sent them, its own certificate first.
    pub chain: Vec<ServerCertificate>,
    /// Whether the chain verifies against the public web roots and is valid for the host in
    /// the url, i.e. would be accepted without any pin.
    pub publicly_trusted: bool,
}

/// One certificate from a server's chain.
#[derive(uniffi::Record)]
pub struct ServerCertificate {
    /// DER encoding.
    pub der: Vec<u8>,
    /// SHA-256 fingerprint of `der` as uppercase hex pairs joined by colons, as
    /// `openssl x509 -fingerprint -sha256` shows it.
    pub sha256: String,
}

fn format_fingerprint(fingerprint: &[u8; 32]) -> String {
    fingerprint
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(":")
}

fn parse_fingerprint(text: &str) -> Result<[u8; 32], ElectrumError> {
    let hex: String = text
        .chars()
        .filter(|c| *c != ':' && !c.is_whitespace())
        .collect();
    let invalid = || ElectrumError::Message {
        error_message: format!("certificate fingerprint must be 64 hex digits: {text:?}"),
    };
    if hex.len() != 64 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(invalid());
    }
    let mut fingerprint = [0u8; 32];
    for (i, byte) in fingerprint.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).map_err(|_| invalid())?;
    }
    Ok(fingerprint)
}

/// Response to an ElectrumClient.server_features request.
#[derive(uniffi::Record)]
pub struct ServerFeaturesRes {
    /// Server version reported.
    pub server_version: String,
    /// Hash of the genesis block.
    pub genesis_hash: Arc<BlockHash>,
    /// Minimum supported version of the protocol.
    pub protocol_min: String,
    /// Maximum supported version of the protocol.
    pub protocol_max: String,
    /// Hash function used to create the `ScriptHash`.
    pub hash_function: Option<String>,
    /// Pruned height of the server.
    pub pruning: Option<i64>,
}

impl TryFrom<BdkServerFeaturesRes> for ServerFeaturesRes {
    type Error = ElectrumError;

    fn try_from(value: BdkServerFeaturesRes) -> Result<ServerFeaturesRes, ElectrumError> {
        let hash_str = value.genesis_hash.to_hex_string(Case::Lower);
        let blockhash = hash_str
            .parse::<bdk_wallet::bitcoin::BlockHash>()
            .map_err(|err| ElectrumError::InvalidResponse {
                error_message: format!(
                    "invalid genesis hash returned by server: {hash_str} ({err})"
                ),
            })?;

        Ok(ServerFeaturesRes {
            server_version: value.server_version,
            genesis_hash: Arc::new(BlockHash(blockhash)),
            protocol_min: value.protocol_min,
            protocol_max: value.protocol_max,
            hash_function: value.hash_function,
            pruning: value.pruning,
        })
    }
}

/// Notification of a new block header.
#[derive(uniffi::Record)]
pub struct HeaderNotification {
    /// New block height.
    pub height: u64,
    /// Newly added header.
    pub header: Header,
}

impl From<BdkHeaderNotification> for HeaderNotification {
    fn from(value: BdkHeaderNotification) -> HeaderNotification {
        HeaderNotification {
            height: value.height as u64,
            header: value.header.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{format_fingerprint, parse_fingerprint};

    const STARTOS_ROOT: &str =
        "F6:33:72:A6:52:11:85:69:86:42:45:93:F6:F1:E3:EF:F4:72:89:26:5B:29:C6:64:6E:1F:1B:59:82:3B:D1:C1";

    #[test]
    fn fingerprint_round_trips_through_the_openssl_format() {
        assert_eq!(
            format_fingerprint(&parse_fingerprint(STARTOS_ROOT).unwrap()),
            STARTOS_ROOT
        );
    }

    #[test]
    fn fingerprint_accepts_lowercase_and_spaces_without_colons() {
        let spaced = STARTOS_ROOT.replace(':', " ").to_lowercase();
        let plain = STARTOS_ROOT.replace(':', "");
        let expected = parse_fingerprint(STARTOS_ROOT).unwrap();
        assert_eq!(parse_fingerprint(&spaced).unwrap(), expected);
        assert_eq!(parse_fingerprint(&plain).unwrap(), expected);
    }

    #[test]
    fn fingerprint_rejects_wrong_length_and_non_hex() {
        for bad in [
            "",
            &STARTOS_ROOT[..STARTOS_ROOT.len() - 3],
            &format!("{STARTOS_ROOT}:00"),
            &STARTOS_ROOT.replacen('F', "G", 1),
            // SHA-1 length, as some tools show by default.
            "AB:CD:EF:01:23:45:67:89:AB:CD:EF:01:23:45:67:89:AB:CD:EF:01",
        ] {
            assert!(parse_fingerprint(bad).is_err(), "accepted {:?}", bad);
        }
    }
}
