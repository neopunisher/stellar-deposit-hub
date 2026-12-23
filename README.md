# deposit-hub: one contract, unlimited deposit addresses

Give every customer their own Stellar deposit address without creating an account, a trustline or a sweep job for each of them.

Protocol 30 ("Bell") added **muxed contract addresses** (`W...`): a contract id plus a 64-bit id. A SEP-41 token that receives a transfer to `W(hub, 42)` credits the plain hub contract and puts `to_muxed_id = 42` in the transfer event. `deposit-hub` turns that into a small custody system:

- **One balance entry** holds everyone's funds. No sweeping.
- **Users register an id** and get the deposit address `W(hub, id)`. Anyone can pay it with a normal token transfer (verified here with the JS SDK; wallet UI support for `W...` addresses was not checked).
- **An operator indexer** reads the token events and posts them to the contract. The contract keeps the operator honest: each event can be credited once, and total credits can never exceed what the hub really holds.
- **Users withdraw** their own credited balance, authorized by their own key.

Built for Stellar Hacks: Full Orbit ("One contract, a million deposit addresses" prompt).

## Who it is for

Exchanges, payroll and invoicing apps, wallets with custodial sub-accounts, and anyone who needs per-user or per-invoice deposit addresses at scale.

## What works (verified on testnet)

- `contracts/deposit-hub`: `register`, `credit` (operator), `withdraw` (owner), views `balance`, `owner`, `owed`, `held`. 8 unit tests.
- `demo/lib.mjs`: builds `W...` addresses and scans token events sent to a hub (`getEvents` with a topic filter).
- `demo/indexer.mjs`: credits new deposits (one-shot or `--loop`), resumes from a cursor file.
- `demo/demo.mjs`: end-to-end run on testnet.

### Testnet proof (run of 2026-12-21)

| Item | Value |
| --- | --- |
| Hub contract | `CAMFUSNZNVYZCHRTA75UKDMF24IBK5RYS7FNVFVFB5466AVWAYLGLSE2` |
| Deploy tx | `6426446044e535dcdb326d540024b4710f4f6169b53d13f6fd72cf392cc3c553` |
| 30 XLM to user 1's `W...` address | `b45fc5cd4d5d6170e4fdb06ff1459cf25bfeb1e0c1de09fa61ba9e557049a11d` |
| 12 XLM to user 2's `W...` address | `5fc705c13b0a9a7693cfb0397f1186eb1f548c8fb5f7df9f0bea84d8a26e4f89` |
| 5 XLM to user 1's `W...` address | `532d67c3ac46ad34616ade697cd5f5772a7badc9758cf6d6ad23e9aa0ec6d315` |
| User 1 withdraws 10 XLM | `a00c93c6c2a239aa1748cfcf655082c1216e255bedd17d1cdec87184e224d671` |

The run shows the hub holding 47 XLM in one balance, the indexer crediting 35 and 12 XLM to users 1 and 2, a re-scan being rejected as already credited, owed = held = 47, and a second user failing to withdraw someone else's balance.

## How to run

**One command:** `make demo` (builds, installs dependencies and runs the demo; needs Rust and Node 22.12+; `make test` runs the unit tests only). The step-by-step version is below.

Requirements: Rust with the `wasm32v1-none` target, Node 22.12+.

```sh
rustup target add wasm32v1-none
export STELLAR_CLI_VERSION=30.0.1   # soroban-sdk 30 needs this outside the stellar CLI

cargo test                                          # contract unit tests
cargo build --release --target wasm32v1-none        # build the wasm

cd demo && npm install && node demo.mjs             # testnet end-to-end demo
```

No secrets needed; the demo creates and friendbot-funds throwaway accounts. Optional: `RPC_URL`, `WASM`.
If your environment needs an explicit proxy for Node's fetch, set `NODE_USE_ENV_PROXY=1`.

Run the indexer on its own against an existing hub:

```sh
HUB=C... OPERATOR_SECRET=S... node indexer.mjs --from-ledger <n> --loop
```

## Honest limits

- **The operator is trusted for attribution.** Token events are not readable by contracts, so someone must report which id a deposit was for. The contract bounds the damage (each event once, never more than held) but cannot prove which user a deposit belongs to. A misbehaving operator could credit user A with user B's deposit.
- Only deposits that carry a mux id are credited. Plain transfers to the hub address are left unattributed (the indexer reports them).
- Event history on RPC is limited (about a week), so the indexer must run regularly or start from a known ledger.
- No operator rotation, pausing or fees yet.
- Unaudited. Testnet only. Demo uses XLM; any SEP-41 token works the same way.
