//! Building the EIP-1559 transaction for a transfer. Signing stays in the send worker.

use crate::evm::{self, Eip1559Tx};
use crate::model::{Asset, Network};

use super::{ChainError, Fees};

/// Builds the EIP-1559 transaction for a transfer, without signing it.
pub fn build_transfer(
    from: &str,
    to: &str,
    asset: Asset,
    amount: u128,
    nonce: u64,
    fees: Fees,
    gas_limit: u64,
) -> Result<Eip1559Tx, ChainError> {
    let _ = from;
    let recipient =
        evm::address_bytes(to).ok_or_else(|| ChainError::new("not a valid recipient address"))?;
    let (to, value, data) = if asset.is_native() {
        (recipient, amount, Vec::new())
    } else {
        let contract = asset
            .contract()
            .and_then(evm::address_bytes)
            .ok_or_else(|| ChainError::new("asset has no Polygon contract"))?;
        (contract, 0, evm::erc20_transfer(&recipient, amount))
    };
    Ok(Eip1559Tx {
        chain_id: Network::Mainnet.chain_id(),
        nonce,
        max_priority_fee_per_gas: fees.max_priority_fee(),
        max_fee_per_gas: fees.max_fee(),
        gas_limit,
        to,
        value,
        data,
    })
}
