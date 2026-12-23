// End-to-end testnet demo of the muxed deposit hub.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { Keypair, Operation, Asset, Address, hash, xdr } from '@stellar/stellar-sdk';
import { server, PASSPHRASE, fund, send, call, view, addr, i128, u64, depositAddress, sleep } from './lib.mjs';
import { runOnce } from './indexer.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const WASM = process.env.WASM ?? path.join(here, '../target/wasm32v1-none/release/deposit_hub.wasm');
const X = 10_000_000n; // 1 XLM in stroops
const log = (...a) => console.log(...a);

const operator = Keypair.random();
const alice = Keypair.random();
const bob = Keypair.random();
const payer = Keypair.random(); // an exchange customer / payroll sender
for (const k of [operator, alice, bob, payer]) await fund(k);
const native = Asset.native().contractId(PASSPHRASE);

// Deploy the hub
const wasm = fs.readFileSync(WASM);
await send(operator, Operation.uploadContractWasm({ wasm }));
const dep = await send(operator, Operation.createCustomContract({
  address: new Address(operator.publicKey()), wasmHash: hash(wasm),
  salt: Buffer.from(hash(Buffer.from(String(Date.now())))),
  constructorArgs: [addr(operator.publicKey()), xdr.ScVal.scvVec([addr(native)])],
}));
const hub = Address.fromScVal(dep.result.returnValue).toString();
log('hub contract      ', hub, '\ndeploy tx         ', dep.hash);

// Register two users: each gets a numeric id and therefore a deposit address
await send(alice, call(hub, 'register', [addr(alice.publicKey())]));
const idA = 1n;
await send(bob, call(hub, 'register', [addr(bob.publicKey())]));
const idB = 2n;
log('alice deposit addr', depositAddress(hub, idA));
log('bob   deposit addr', depositAddress(hub, idB));

// Customers pay the muxed addresses with a plain SEP-41 transfer (XLM here)
const startLedger = (await server.getLatestLedger()).sequence;
const pay = async (id, xlm) => {
  const r = await send(payer, call(native, 'transfer', [addr(payer.publicKey()), addr(depositAddress(hub, id)), i128(BigInt(xlm) * X)]));
  log(`deposit ${xlm} XLM -> id ${id}  tx`, r.hash);
};
await pay(idA, 30);
await pay(idB, 12);
await pay(idA, 5);

log('\nhub holds         ', Number(await view(operator, hub, 'held', [addr(native)])) / 1e7, 'XLM (one balance entry)');
log('credited so far   ', Number(await view(operator, hub, 'owed', [addr(native)])) / 1e7, 'XLM');

// The indexer reads the transfer events and credits each user
await sleep(5000);
const r1 = await runOnce({ hubId: hub, operator, startLedger });
log('\nindexer credited  ', r1.credited.length, 'deposits');
for (const id of [idA, idB]) log(`balance of id ${id}  `, Number(await view(operator, hub, 'balance', [u64(id), addr(native)])) / 1e7, 'XLM');

// Re-running the indexer cannot double-credit
const r2 = await runOnce({ hubId: hub, operator, startLedger });
log('re-scan credited  ', r2.credited.length, '(duplicates are rejected on-chain)');
log('owed vs held      ', Number(await view(operator, hub, 'owed', [addr(native)])) / 1e7, '/', Number(await view(operator, hub, 'held', [addr(native)])) / 1e7);

// Alice withdraws to her own account
const w = await send(alice, call(hub, 'withdraw', [u64(idA), addr(native), i128(10n * X), addr(alice.publicKey())]));
log('\nalice withdrew 10 XLM  tx', w.hash);
log('alice balance left', Number(await view(operator, hub, 'balance', [u64(idA), addr(native)])) / 1e7, 'XLM');

// Bob cannot withdraw alice's money
try { await send(bob, call(hub, 'withdraw', [u64(idA), addr(native), i128(X), addr(bob.publicKey())])); log('UNEXPECTED: bob withdrew'); process.exitCode = 1; }
catch (e) { log('bob withdraw from alice rejected:', String(e.message).slice(0, 80)); }
