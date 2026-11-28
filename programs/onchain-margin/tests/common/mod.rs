#![allow(dead_code, clippy::result_large_err)]

use {
    anchor_lang::{
        prelude::Pubkey,
        solana_program::{instruction::Instruction, program_pack::Pack, system_program},
        AccountDeserialize, InstructionData, ToAccountMetas,
    },
    anchor_spl::token::spl_token,
    litesvm::{
        types::{FailedTransactionMetadata, TransactionMetadata},
        LiteSVM,
    },
    onchain_margin::constants::*,
    solana_account::Account,
    solana_keypair::Keypair,
    solana_message::{Message, VersionedMessage},
    solana_signer::Signer,
    solana_transaction::versioned::VersionedTransaction,
};

pub const USD: u64 = 1_000_000;
pub const BTC: u64 = 100_000_000;
pub const MAX_PRICE_AGE: u64 = 25;

pub const USDC_FEED: u8 = 0;
pub const BTC_FEED: u8 = 1;

pub type Sent = Result<TransactionMetadata, FailedTransactionMetadata>;

pub struct Env {
    pub svm: LiteSVM,
    pub admin: Keypair,
}

pub fn exchange() -> Pubkey {
    Pubkey::find_program_address(&[EXCHANGE_SEED], &onchain_margin::id()).0
}

pub fn feed(id: u8) -> Pubkey {
    Pubkey::find_program_address(&[FEED_SEED, &[id]], &onchain_margin::id()).0
}

pub fn vault(mint: &Pubkey) -> Pubkey {
    Pubkey::find_program_address(&[VAULT_SEED, mint.as_ref()], &onchain_margin::id()).0
}

pub fn margin(owner: &Pubkey) -> Pubkey {
    Pubkey::find_program_address(&[MARGIN_SEED, owner.as_ref()], &onchain_margin::id()).0
}

impl Env {
    /// A fresh chain with the program loaded and a funded admin.
    pub fn new() -> Self {
        let mut svm = LiteSVM::new();
        let bytes = include_bytes!(concat!(
            env!("CARGO_TARGET_TMPDIR"),
            "/../deploy/onchain_margin.so"
        ));
        svm.add_program(onchain_margin::id(), bytes).unwrap();
        let admin = Keypair::new();
        svm.airdrop(&admin.pubkey(), 10_000_000_000).unwrap();
        Self { svm, admin }
    }

    /// A chain with the exchange initialized.
    pub fn initialized() -> Self {
        let mut env = Self::new();
        let admin = env.admin.insecure_clone();
        env.initialize(&admin, MAX_PRICE_AGE).unwrap();
        env
    }

    pub fn funded(&mut self) -> Keypair {
        let key = Keypair::new();
        self.svm.airdrop(&key.pubkey(), 10_000_000_000).unwrap();
        key
    }

    pub fn send(&mut self, instruction: Instruction, signer: &Keypair) -> Sent {
        self.svm.expire_blockhash();
        let message = Message::new_with_blockhash(
            &[instruction],
            Some(&signer.pubkey()),
            &self.svm.latest_blockhash(),
        );
        let transaction =
            VersionedTransaction::try_new(VersionedMessage::Legacy(message), &[signer]).unwrap();
        self.svm.send_transaction(transaction)
    }

    pub fn read<T: AccountDeserialize>(&self, address: &Pubkey) -> T {
        let account = self.svm.get_account(address).unwrap();
        T::try_deserialize(&mut account.data.as_slice()).unwrap()
    }

    /// Writes a token mint straight into the chain's state.
    pub fn mint(&mut self, decimals: u8) -> Pubkey {
        let address = Pubkey::new_unique();
        let mut data = vec![0; spl_token::state::Mint::LEN];
        spl_token::state::Mint {
            decimals,
            is_initialized: true,
            ..Default::default()
        }
        .pack_into_slice(&mut data);
        self.svm
            .set_account(
                address,
                Account {
                    lamports: 1_000_000_000,
                    data,
                    owner: spl_token::ID,
                    executable: false,
                    rent_epoch: 0,
                },
            )
            .unwrap();
        address
    }

    pub fn initialize(&mut self, admin: &Keypair, max_price_age: u64) -> Sent {
        let instruction = Instruction::new_with_bytes(
            onchain_margin::id(),
            &onchain_margin::instruction::Initialize { max_price_age }.data(),
            onchain_margin::accounts::Initialize {
                admin: admin.pubkey(),
                exchange: exchange(),
                system_program: system_program::ID,
            }
            .to_account_metas(None),
        );
        self.send(instruction, admin)
    }

    pub fn create_feed(&mut self, admin: &Keypair, id: u8) -> Sent {
        let instruction = Instruction::new_with_bytes(
            onchain_margin::id(),
            &onchain_margin::instruction::CreateFeed { id }.data(),
            onchain_margin::accounts::CreateFeed {
                admin: admin.pubkey(),
                exchange: exchange(),
                feed: feed(id),
                system_program: system_program::ID,
            }
            .to_account_metas(None),
        );
        self.send(instruction, admin)
    }

    pub fn set_price(&mut self, admin: &Keypair, id: u8, price: u64) -> Sent {
        let instruction = Instruction::new_with_bytes(
            onchain_margin::id(),
            &onchain_margin::instruction::SetPrice { price }.data(),
            onchain_margin::accounts::SetPrice {
                admin: admin.pubkey(),
                exchange: exchange(),
                feed: feed(id),
            }
            .to_account_metas(None),
        );
        self.send(instruction, admin)
    }

    pub fn add_collateral(
        &mut self,
        admin: &Keypair,
        mint: &Pubkey,
        feed_id: u8,
        haircut_bps: u16,
    ) -> Sent {
        let instruction = Instruction::new_with_bytes(
            onchain_margin::id(),
            &onchain_margin::instruction::AddCollateral { haircut_bps }.data(),
            onchain_margin::accounts::AddCollateral {
                admin: admin.pubkey(),
                exchange: exchange(),
                mint: *mint,
                feed: feed(feed_id),
                vault: vault(mint),
                token_program: spl_token::ID,
                system_program: system_program::ID,
            }
            .to_account_metas(None),
        );
        self.send(instruction, admin)
    }

    pub fn add_market(
        &mut self,
        admin: &Keypair,
        feed_id: u8,
        decimals: u8,
        initial_bps: u16,
        maintenance_bps: u16,
    ) -> Sent {
        let instruction = Instruction::new_with_bytes(
            onchain_margin::id(),
            &onchain_margin::instruction::AddMarket {
                decimals,
                initial_bps,
                maintenance_bps,
            }
            .data(),
            onchain_margin::accounts::AddMarket {
                admin: admin.pubkey(),
                exchange: exchange(),
                feed: feed(feed_id),
            }
            .to_account_metas(None),
        );
        self.send(instruction, admin)
    }

    pub fn open_account(&mut self, owner: &Keypair) -> Sent {
        let instruction = Instruction::new_with_bytes(
            onchain_margin::id(),
            &onchain_margin::instruction::OpenAccount {}.data(),
            onchain_margin::accounts::OpenAccount {
                owner: owner.pubkey(),
                margin: margin(&owner.pubkey()),
                system_program: system_program::ID,
            }
            .to_account_metas(None),
        );
        self.send(instruction, owner)
    }
}

/// The program's own error number a failed transaction carries.
pub fn custom_error(sent: Sent) -> u32 {
    let failed = sent.expect_err("the transaction succeeded");
    let text = format!("{:?}", failed.err);
    let start = text
        .find("Custom(")
        .unwrap_or_else(|| panic!("not a program error: {text}"))
        + "Custom(".len();
    let end = start + text[start..].find(')').unwrap();
    text[start..end].parse().unwrap()
}

pub fn code(error: onchain_margin::error::ErrorCode) -> u32 {
    error.into()
}

/// Anchor's own numbers for the account checks it runs before a handler.
pub const HAS_ONE: u32 = 2001;
pub const SEEDS: u32 = 2006;
pub const WRONG_OWNER: u32 = 3007;
pub const NOT_INITIALIZED: u32 = 3012;
/// The system program's number for creating an account that exists.
pub const ALREADY_IN_USE: u32 = 0;
