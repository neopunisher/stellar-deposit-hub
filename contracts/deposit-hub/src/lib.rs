#![no_std]
//! deposit-hub: one on-chain address, unlimited per-user deposit addresses.
//!
//! Protocol 30 added muxed *contract* addresses (`W...`): the contract id plus
//! a u64. A SEP-41 token that receives a transfer to `W(hub, id)` credits the
//! balance of the plain hub contract and puts `to_muxed_id = id` in the
//! transfer event. So every user gets their own deposit address, yet funds
//! sit in a single balance entry and never need sweeping.
//!
//! The token event is visible off-chain only, so an operator (the indexer in
//! `demo/`) posts credits here. The contract limits that operator: a
//! reference id can be used once, only tokens fixed at deploy time can be
//! credited, and total credits can never exceed the tokens the hub really
//! holds. The operator role can be handed over with `rotate_operator`.

use soroban_sdk::{
    contract, contracterror, contractevent, contractimpl, contracttype, token, Address, BytesN,
    Env, Vec,
};

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum Error {
    UnknownId = 1,
    AlreadyCredited = 2,
    NotBacked = 3,
    InsufficientBalance = 4,
    BadAmount = 5,
    TokenNotAllowed = 6,
}

#[contracttype]
#[derive(Clone)]
enum Key {
    Operator,
    Tokens,
    NextId,
    Owner(u64),
    Bal(u64, Address),
    Owed(Address),
    Seen(BytesN<32>),
}

#[contractevent]
pub struct Registered {
    #[topic]
    pub id: u64,
    pub owner: Address,
}

#[contractevent]
pub struct Credited {
    #[topic]
    pub id: u64,
    pub token: Address,
    pub amount: i128,
    pub ref_id: BytesN<32>,
}

#[contractevent]
pub struct Withdrawn {
    #[topic]
    pub id: u64,
    pub token: Address,
    pub amount: i128,
    pub to: Address,
}

#[contract]
pub struct DepositHub;

#[contractimpl]
impl DepositHub {
    /// `tokens` is the fixed list of token contracts the hub will credit.
    pub fn __constructor(env: Env, operator: Address, tokens: Vec<Address>) {
        env.storage().instance().set(&Key::Operator, &operator);
        env.storage().instance().set(&Key::Tokens, &tokens);
        env.storage().instance().set(&Key::NextId, &1u64);
    }

    /// Hand the operator role to a new address. Both the current and the new
    /// operator must sign, so a mistyped address cannot lock the hub.
    pub fn rotate_operator(env: Env, new_operator: Address) {
        let operator: Address = env.storage().instance().get(&Key::Operator).unwrap();
        operator.require_auth();
        new_operator.require_auth();
        env.storage().instance().set(&Key::Operator, &new_operator);
    }

    pub fn operator(env: Env) -> Address {
        env.storage().instance().get(&Key::Operator).unwrap()
    }

    pub fn tokens(env: Env) -> Vec<Address> {
        env.storage().instance().get(&Key::Tokens).unwrap()
    }

    /// Create a deposit id for `owner`. Anyone can register for themselves;
    /// the deposit address is the muxed contract address (hub, id).
    pub fn register(env: Env, owner: Address) -> u64 {
        owner.require_auth();
        let id: u64 = env.storage().instance().get(&Key::NextId).unwrap();
        env.storage().instance().set(&Key::NextId, &(id + 1));
        env.storage().persistent().set(&Key::Owner(id), &owner);
        Registered { id, owner }.publish(&env);
        id
    }

    /// Operator posts a deposit it saw in a token transfer event.
    /// `ref_id` is a 32-byte id of that event (e.g. sha256 of the RPC event
    /// id); each one can be credited only once. Fails if the credit would
    /// leave the hub owing more than it holds of `token`.
    pub fn credit(
        env: Env,
        id: u64,
        token: Address,
        amount: i128,
        ref_id: BytesN<32>,
    ) -> Result<(), Error> {
        let operator: Address = env.storage().instance().get(&Key::Operator).unwrap();
        operator.require_auth();
        if amount <= 0 {
            return Err(Error::BadAmount);
        }
        let tokens: Vec<Address> = env.storage().instance().get(&Key::Tokens).unwrap();
        if !tokens.contains(&token) {
            return Err(Error::TokenNotAllowed);
        }
        if !env.storage().persistent().has(&Key::Owner(id)) {
            return Err(Error::UnknownId);
        }
        let seen = Key::Seen(ref_id.clone());
        if env.storage().persistent().has(&seen) {
            return Err(Error::AlreadyCredited);
        }
        let owed = Self::owed(env.clone(), token.clone()) + amount;
        let held = token::Client::new(&env, &token).balance(&env.current_contract_address());
        if owed > held {
            return Err(Error::NotBacked);
        }
        env.storage().persistent().set(&seen, &true);
        env.storage()
            .persistent()
            .set(&Key::Owed(token.clone()), &owed);
        let bk = Key::Bal(id, token.clone());
        let bal: i128 = env.storage().persistent().get(&bk).unwrap_or(0);
        env.storage().persistent().set(&bk, &(bal + amount));
        Credited {
            id,
            token,
            amount,
            ref_id,
        }
        .publish(&env);
        Ok(())
    }

    /// The owner of `id` withdraws credited funds to any address.
    pub fn withdraw(
        env: Env,
        id: u64,
        token: Address,
        amount: i128,
        to: Address,
    ) -> Result<(), Error> {
        let owner: Address = env
            .storage()
            .persistent()
            .get(&Key::Owner(id))
            .ok_or(Error::UnknownId)?;
        owner.require_auth();
        if amount <= 0 {
            return Err(Error::BadAmount);
        }
        let bk = Key::Bal(id, token.clone());
        let bal: i128 = env.storage().persistent().get(&bk).unwrap_or(0);
        if bal < amount {
            return Err(Error::InsufficientBalance);
        }
        env.storage().persistent().set(&bk, &(bal - amount));
        let ok = Key::Owed(token.clone());
        let owed: i128 = env.storage().persistent().get(&ok).unwrap_or(0);
        env.storage().persistent().set(&ok, &(owed - amount));
        token::Client::new(&env, &token).transfer(&env.current_contract_address(), &to, &amount);
        Withdrawn {
            id,
            token,
            amount,
            to,
        }
        .publish(&env);
        Ok(())
    }

    pub fn balance(env: Env, id: u64, token: Address) -> i128 {
        env.storage()
            .persistent()
            .get(&Key::Bal(id, token))
            .unwrap_or(0)
    }

    pub fn owner(env: Env, id: u64) -> Option<Address> {
        env.storage().persistent().get(&Key::Owner(id))
    }

    /// Total credited to users and not yet withdrawn.
    pub fn owed(env: Env, token: Address) -> i128 {
        env.storage()
            .persistent()
            .get(&Key::Owed(token))
            .unwrap_or(0)
    }

    /// What the hub actually holds. `held >= owed` at credit time (a token that claws back or takes fees can break it later).
    pub fn held(env: Env, token: Address) -> i128 {
        token::Client::new(&env, &token).balance(&env.current_contract_address())
    }
}

#[cfg(test)]
mod test;
