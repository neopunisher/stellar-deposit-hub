#![cfg(test)]
extern crate std;
use super::*;
use soroban_sdk::{
    testutils::Address as _,
    token::{StellarAssetClient, TokenClient},
    vec, Address, BytesN, Env,
};

struct T {
    env: Env,
    hub: DepositHubClient<'static>,
    hub_addr: Address,
    token: Address,
    sac: StellarAssetClient<'static>,
    tok: TokenClient<'static>,
    alice: Address,
    operator: Address,
}

fn setup() -> T {
    let env = Env::default();
    env.mock_all_auths();
    let operator = Address::generate(&env);
    let issuer = Address::generate(&env);
    let sac_contract = env.register_stellar_asset_contract_v2(issuer);
    let token = sac_contract.address();
    let hub_addr = env.register(DepositHub, (operator.clone(), vec![&env, token.clone()]));
    let hub = DepositHubClient::new(&env, &hub_addr);
    let sac = StellarAssetClient::new(&env, &token);
    let tok = TokenClient::new(&env, &token);
    let alice = Address::generate(&env);
    T {
        env,
        hub,
        hub_addr,
        token,
        sac,
        tok,
        alice,
        operator,
    }
}

fn r(env: &Env, n: u8) -> BytesN<32> {
    BytesN::from_array(env, &[n; 32])
}

#[test]
fn register_assigns_sequential_ids() {
    let t = setup();
    let bob = Address::generate(&t.env);
    assert_eq!(t.hub.register(&t.alice), 1);
    assert_eq!(t.hub.register(&bob), 2);
    assert_eq!(t.hub.owner(&2), Some(bob));
    assert_eq!(t.hub.owner(&9), None);
}

#[test]
fn credit_then_withdraw() {
    let t = setup();
    let id = t.hub.register(&t.alice);
    t.sac.mint(&t.hub_addr, &1_000); // deposit lands on the hub's single balance
    t.hub.credit(&id, &t.token, &1_000, &r(&t.env, 1));
    assert_eq!(t.hub.balance(&id, &t.token), 1_000);
    assert_eq!(t.hub.owed(&t.token), 1_000);
    let dest = Address::generate(&t.env);
    t.hub.withdraw(&id, &t.token, &400, &dest);
    assert_eq!(t.tok.balance(&dest), 400);
    assert_eq!(t.hub.balance(&id, &t.token), 600);
    assert_eq!(t.hub.owed(&t.token), 600);
    assert_eq!(t.hub.held(&t.token), 600);
}

#[test]
fn same_event_cannot_be_credited_twice() {
    let t = setup();
    let id = t.hub.register(&t.alice);
    t.sac.mint(&t.hub_addr, &1_000);
    t.hub.credit(&id, &t.token, &100, &r(&t.env, 1));
    assert_eq!(
        t.hub.try_credit(&id, &t.token, &100, &r(&t.env, 1)),
        Err(Ok(Error::AlreadyCredited))
    );
}

#[test]
fn cannot_credit_more_than_held() {
    let t = setup();
    let id = t.hub.register(&t.alice);
    t.sac.mint(&t.hub_addr, &500);
    t.hub.credit(&id, &t.token, &300, &r(&t.env, 1));
    assert_eq!(
        t.hub.try_credit(&id, &t.token, &300, &r(&t.env, 2)),
        Err(Ok(Error::NotBacked))
    );
}

#[test]
fn unknown_id_and_bad_amount_rejected() {
    let t = setup();
    t.sac.mint(&t.hub_addr, &500);
    assert_eq!(
        t.hub.try_credit(&7, &t.token, &1, &r(&t.env, 1)),
        Err(Ok(Error::UnknownId))
    );
    let id = t.hub.register(&t.alice);
    assert_eq!(
        t.hub.try_credit(&id, &t.token, &0, &r(&t.env, 1)),
        Err(Ok(Error::BadAmount))
    );
}

#[test]
fn cannot_withdraw_more_than_balance() {
    let t = setup();
    let id = t.hub.register(&t.alice);
    t.sac.mint(&t.hub_addr, &1_000);
    t.hub.credit(&id, &t.token, &100, &r(&t.env, 1));
    let dest = Address::generate(&t.env);
    assert_eq!(
        t.hub.try_withdraw(&id, &t.token, &101, &dest),
        Err(Ok(Error::InsufficientBalance))
    );
}

#[test]
fn users_are_isolated() {
    let t = setup();
    let bob = Address::generate(&t.env);
    let a = t.hub.register(&t.alice);
    let b = t.hub.register(&bob);
    t.sac.mint(&t.hub_addr, &1_000);
    t.hub.credit(&a, &t.token, &700, &r(&t.env, 1));
    t.hub.credit(&b, &t.token, &300, &r(&t.env, 2));
    let dest = Address::generate(&t.env);
    assert_eq!(
        t.hub.try_withdraw(&b, &t.token, &400, &dest),
        Err(Ok(Error::InsufficientBalance))
    );
    assert_eq!(t.hub.balance(&a, &t.token), 700);
}

#[test]
fn withdraw_and_credit_need_the_right_signatures() {
    let t = setup();
    let id = t.hub.register(&t.alice);
    t.sac.mint(&t.hub_addr, &1_000);
    t.hub.credit(&id, &t.token, &500, &r(&t.env, 1));
    let dest = Address::generate(&t.env);

    // Drop every mocked authorization: nobody has signed anything now.
    t.env.set_auths(&[]);
    assert!(t.hub.try_withdraw(&id, &t.token, &100, &dest).is_err());
    assert!(t
        .hub
        .try_credit(&id, &t.token, &100, &r(&t.env, 2))
        .is_err());
    assert!(t.hub.try_register(&dest).is_err());
    assert_eq!(t.hub.balance(&id, &t.token), 500);
    assert_eq!(t.tok.balance(&dest), 0);

    // With the owner's authorization the same withdrawal works.
    t.env.mock_all_auths();
    t.hub.withdraw(&id, &t.token, &100, &dest);
    assert_eq!(t.tok.balance(&dest), 100);
}

#[test]
fn only_allowlisted_tokens_can_be_credited() {
    let t = setup();
    let id = t.hub.register(&t.alice);
    let other = Address::generate(&t.env);
    assert_eq!(
        t.hub.try_credit(&id, &other, &1, &r(&t.env, 1)),
        Err(Ok(Error::TokenNotAllowed))
    );
    assert_eq!(t.hub.tokens(), vec![&t.env, t.token.clone()]);
}

#[test]
fn operator_can_be_rotated_and_the_new_one_signs_credits() {
    let t = setup();
    let id = t.hub.register(&t.alice);
    t.sac.mint(&t.hub_addr, &1_000);
    let new_op = Address::generate(&t.env);

    // Without any signature the rotation is refused.
    t.env.set_auths(&[]);
    assert!(t.hub.try_rotate_operator(&new_op).is_err());
    assert_eq!(t.hub.operator(), t.operator);

    // Rotation needs both the current and the new operator to sign.
    t.env.mock_all_auths();
    t.hub.rotate_operator(&new_op);
    let signers: std::vec::Vec<Address> = t.env.auths().iter().map(|(a, _)| a.clone()).collect();
    assert!(signers.contains(&t.operator) && signers.contains(&new_op));
    assert_eq!(t.hub.operator(), new_op);

    // From now on credits are authorized by the new operator, not the old one.
    t.hub.credit(&id, &t.token, &100, &r(&t.env, 7));
    let signers: std::vec::Vec<Address> = t.env.auths().iter().map(|(a, _)| a.clone()).collect();
    assert_eq!(signers, std::vec![new_op]);
}
