//! Ethereum primitives the wallet needs: key derivation, EIP-1559 signing and the small bits of
//! hex/RLP encoding a transaction is made of.
//!
//! Pure functions only. No Rune, no I/O and no network: the chain layer calls this, the vault
//! stores the key, and this module never keeps one after it returns.

use k256::ecdsa::{RecoveryId, Signature, SigningKey, VerifyingKey};
use sha3::{Digest, Keccak256};
use zeroize::Zeroizing;

/// Polygon PoS mainnet. The app has no other chain.
pub const CHAIN_ID: u64 = 137;

/// USDT on Polygon (6 decimals).
pub const USDT: &str = "0xc2132d05d31c914a87c6611c10748aeb04b58e8f";
/// Native USDC on Polygon (6 decimals).
pub const USDC: &str = "0x3c499c542cef5e3811e1192ce70d8cc03d5c3359";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CryptoError {
    /// The bytes were not a valid secp256k1 secret key.
    Key,
    /// A signature could not be produced or parsed.
    Sign,
}

/// Keccak-256, the hash Ethereum uses (not SHA3-256, despite the shared name).
pub fn keccak256(data: &[u8]) -> [u8; 32] {
    let mut out = [0u8; 32];
    out.copy_from_slice(&Keccak256::digest(data));
    out
}

/// `0x` + lower-case hex.
pub fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(2 + bytes.len() * 2);
    out.push_str("0x");
    for byte in bytes {
        out.push(char::from_digit((byte >> 4) as u32, 16).unwrap());
        out.push(char::from_digit((byte & 0x0f) as u32, 16).unwrap());
    }
    out
}

/// Decodes `0x…` or bare hex. Returns `None` for an odd length or a non-hex character.
pub fn hex_decode(input: &str) -> Option<Vec<u8>> {
    let text = input
        .strip_prefix("0x")
        .or_else(|| input.strip_prefix("0X"))
        .unwrap_or(input);
    if !text.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(text.len() / 2);
    let bytes = text.as_bytes();
    let nibble = |byte: u8| -> Option<u8> {
        match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            b'A'..=b'F' => Some(byte - b'A' + 10),
            _ => None,
        }
    };
    for pair in bytes.as_chunks::<2>().0 {
        out.push(nibble(pair[0])? << 4 | nibble(pair[1])?);
    }
    Some(out)
}

/// A 20-byte address.
pub fn address_bytes(address: &str) -> Option<[u8; 20]> {
    let bytes = hex_decode(address)?;
    bytes.try_into().ok()
}

/// The EOA address for a secret key: keccak256 of the uncompressed public key, last 20 bytes.
pub fn address_from_key(key: &[u8; 32]) -> Result<String, CryptoError> {
    let signing = SigningKey::from_slice(key).map_err(|_| CryptoError::Key)?;
    let verifying = VerifyingKey::from(&signing);
    let point = verifying.to_encoded_point(false);
    let hash = keccak256(&point.as_bytes()[1..]);
    Ok(hex_encode(&hash[12..]))
}

/// Generates a fresh secp256k1 secret key from the operating system's random source.
pub fn generate_key() -> Result<Zeroizing<[u8; 32]>, CryptoError> {
    for _ in 0..16 {
        // Fill the zeroizing buffer in place. A plain `[u8; 32]` local moved into
        // `Zeroizing::new(..)` leaves a second copy on the stack that the wrapper cannot
        // reach; drawing straight into the owned buffer means every copy is wiped on drop.
        let mut key = Zeroizing::new([0u8; 32]);
        getrandom::getrandom(&mut key[..]).map_err(|_| CryptoError::Key)?;
        if SigningKey::from_slice(&key[..]).is_ok() {
            return Ok(key);
        }
    }
    Err(CryptoError::Key)
}

/// Signs a 32-byte digest, returning `r || s || y_parity` in the 65-byte form the vault and the
/// transaction encoder exchange.
pub fn sign_digest(key: &[u8; 32], digest: &[u8; 32]) -> Result<[u8; 65], CryptoError> {
    let signing = SigningKey::from_slice(key).map_err(|_| CryptoError::Key)?;
    let (signature, recovery): (Signature, RecoveryId) = signing
        .sign_prehash_recoverable(digest)
        .map_err(|_| CryptoError::Sign)?;
    let mut out = [0u8; 65];
    out[..64].copy_from_slice(&signature.to_bytes());
    out[64] = recovery.is_y_odd() as u8;
    Ok(out)
}

#[cfg(test)]
/// Recovers the signer's address from a digest and a 65-byte `r || s || y_parity` signature.
/// Used by tests and by anything that has to prove the vault signed with the expected key.
pub fn recover_address(digest: &[u8; 32], signature: &[u8; 65]) -> Result<String, CryptoError> {
    let sig = Signature::from_slice(&signature[..64]).map_err(|_| CryptoError::Sign)?;
    let recid = RecoveryId::from_byte(signature[64]).ok_or(CryptoError::Sign)?;
    let verifying =
        VerifyingKey::recover_from_prehash(digest, &sig, recid).map_err(|_| CryptoError::Sign)?;
    let point = verifying.to_encoded_point(false);
    let hash = keccak256(&point.as_bytes()[1..]);
    Ok(hex_encode(&hash[12..]))
}

/// An EIP-1559 transaction, before it is signed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Eip1559Tx {
    pub chain_id: u64,
    pub nonce: u64,
    pub max_priority_fee_per_gas: u128,
    pub max_fee_per_gas: u128,
    pub gas_limit: u64,
    pub to: [u8; 20],
    pub value: u128,
    pub data: Vec<u8>,
}

impl Eip1559Tx {
    /// The digest the key signs: keccak256(0x02 || rlp(unsigned fields)).
    pub fn signing_hash(&self) -> [u8; 32] {
        let mut payload = vec![0x02];
        payload.extend(self.unsigned_rlp());
        keccak256(&payload)
    }

    /// The raw bytes to hand to eth_sendRawTransaction.
    pub fn encode_signed(&self, signature: &[u8; 65]) -> Vec<u8> {
        let r = trim_integer(&signature[..32]);
        let s = trim_integer(&signature[32..64]);
        let mut fields = self.fields();
        fields.push(rlp_integer(signature[64] as u128));
        fields.push(rlp_bytes(&r));
        fields.push(rlp_bytes(&s));
        let mut raw = vec![0x02];
        raw.extend(rlp_list(&fields));
        raw
    }

    #[cfg(test)]
    /// The transaction hash for a signed transaction.
    pub fn signed_hash(&self, signature: &[u8; 65]) -> [u8; 32] {
        keccak256(&self.encode_signed(signature))
    }

    fn unsigned_rlp(&self) -> Vec<u8> {
        rlp_list(&self.fields())
    }

    fn fields(&self) -> Vec<Vec<u8>> {
        vec![
            rlp_integer(self.chain_id as u128),
            rlp_integer(self.nonce as u128),
            rlp_integer(self.max_priority_fee_per_gas),
            rlp_integer(self.max_fee_per_gas),
            rlp_integer(self.gas_limit as u128),
            rlp_bytes(&self.to),
            rlp_integer(self.value),
            rlp_bytes(&self.data),
            rlp_list(&[]),
        ]
    }
}

/// `transfer(address,uint256)` calldata for an ERC-20 transfer.
pub fn erc20_transfer(to: &[u8; 20], amount: u128) -> Vec<u8> {
    let mut data = Vec::with_capacity(68);
    data.extend([0xa9, 0x05, 0x9c, 0xbb]);
    data.extend([0u8; 12]);
    data.extend(to);
    data.extend([0u8; 16]);
    data.extend(amount.to_be_bytes());
    data
}

/// `balanceOf(address)` calldata.
pub fn erc20_balance_of(address: &[u8; 20]) -> Vec<u8> {
    let mut data = Vec::with_capacity(36);
    data.extend([0x70, 0xa0, 0x82, 0x31]);
    data.extend([0u8; 12]);
    data.extend(address);
    data
}

/// The minimal big-endian bytes of an integer, as RLP wants it (zero is the empty string).
fn trim_integer(bytes: &[u8]) -> Vec<u8> {
    let start = bytes.iter().position(|b| *b != 0).unwrap_or(bytes.len());
    bytes[start..].to_vec()
}

fn rlp_integer(value: u128) -> Vec<u8> {
    let bytes = value.to_be_bytes();
    rlp_bytes(&trim_integer(&bytes))
}

fn rlp_bytes(data: &[u8]) -> Vec<u8> {
    if data.len() == 1 && data[0] < 0x80 {
        return vec![data[0]];
    }
    let mut out = Vec::with_capacity(data.len() + 9);
    if data.len() <= 55 {
        out.push(0x80 + data.len() as u8);
    } else {
        let len = (data.len() as u64).to_be_bytes();
        let len = trim_integer(&len);
        out.push(0xb7 + len.len() as u8);
        out.extend(&len);
    }
    out.extend(data);
    out
}

fn rlp_list(items: &[Vec<u8>]) -> Vec<u8> {
    let len: usize = items.iter().map(|item| item.len()).sum();
    let mut out = Vec::with_capacity(len + 9);
    if len <= 55 {
        out.push(0xc0 + len as u8);
    } else {
        let len_bytes = (len as u64).to_be_bytes();
        let len_bytes = trim_integer(&len_bytes);
        out.push(0xf7 + len_bytes.len() as u8);
        out.extend(&len_bytes);
    }
    for item in items {
        out.extend(item);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_known_secret_key_derives_the_known_address() {
        // The private key 1 has the well-known address 0x7E5F4552091A69125d5DfCb7b8C2659029395Bdf.
        let mut key = [0u8; 32];
        key[31] = 1;
        assert_eq!(
            address_from_key(&key).unwrap(),
            "0x7e5f4552091a69125d5dfcb7b8c2659029395bdf"
        );
    }

    #[test]
    fn a_signature_recovers_the_signing_address() {
        let key = generate_key().unwrap();
        let address = address_from_key(&key).unwrap();
        let digest = keccak256(b"polygon-wallet");
        let signature = sign_digest(&key, &digest).unwrap();
        assert_eq!(recover_address(&digest, &signature).unwrap(), address);
    }

    #[test]
    fn the_signing_hash_is_stable_and_signed_bytes_recover() {
        let key = generate_key().unwrap();
        let address = address_from_key(&key).unwrap();
        let tx = Eip1559Tx {
            chain_id: CHAIN_ID,
            nonce: 7,
            max_priority_fee_per_gas: 30_000_000_000,
            max_fee_per_gas: 60_000_000_000,
            gas_limit: 21_000,
            to: address_bytes("0x4d2a8f6c1b9e7305a8c4f2d61b9e0a3c7f5d8124").unwrap(),
            value: 1_000_000_000_000_000_000,
            data: Vec::new(),
        };
        let digest = tx.signing_hash();
        let signature = sign_digest(&key, &digest).unwrap();
        assert_eq!(recover_address(&digest, &signature).unwrap(), address);
        let raw = tx.encode_signed(&signature);
        assert_eq!(raw[0], 0x02);
        assert_eq!(tx.signed_hash(&signature), keccak256(&raw));
    }

    #[test]
    fn erc20_calldata_has_the_transfer_selector_and_padded_words() {
        let to = address_bytes("0x4d2a8f6c1b9e7305a8c4f2d61b9e0a3c7f5d8124").unwrap();
        let data = erc20_transfer(&to, 1_250_000_000);
        assert_eq!(&data[..4], &[0xa9, 0x05, 0x9c, 0xbb]);
        assert_eq!(&data[4..16], &[0u8; 12]);
        assert_eq!(&data[16..36], &to);
        assert_eq!(&data[36..52], &[0u8; 16]);
        assert_eq!(
            u128::from_be_bytes(data[52..68].try_into().unwrap()),
            1_250_000_000
        );
    }

    #[test]
    fn rlp_encodes_integers_lists_and_short_strings() {
        assert_eq!(rlp_integer(0), vec![0x80]);
        assert_eq!(rlp_integer(127), vec![0x7f]);
        assert_eq!(rlp_integer(128), vec![0x81, 0x80]);
        assert_eq!(rlp_integer(1024), vec![0x82, 0x04, 0x00]);
        assert_eq!(rlp_bytes(&[0]), vec![0x00]);
        assert_eq!(rlp_bytes(&[0, 1]), vec![0x82, 0x00, 0x01]);
        assert_eq!(
            rlp_list(&[rlp_integer(1), rlp_integer(2)]),
            vec![0xc2, 0x01, 0x02]
        );
        assert_eq!(rlp_list(&[]), vec![0xc0]);
    }

    #[test]
    fn hex_round_trips_and_refuses_bad_input() {
        assert_eq!(hex_decode("0x00ff10").unwrap(), vec![0, 255, 16]);
        assert_eq!(hex_encode(&[0, 255, 16]), "0x00ff10");
        assert!(hex_decode("0x0").is_none());
        assert!(hex_decode("0xzz").is_none());
    }
}
