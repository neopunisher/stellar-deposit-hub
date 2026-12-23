// Operator indexer: reads token transfer events sent to the hub's muxed
// deposit addresses and posts them to the hub contract with `credit`.
// Usage: HUB=C... OPERATOR_SECRET=S... node indexer.mjs [--from-ledger N] [--loop]
import fs from 'node:fs';
import { Keypair } from '@stellar/stellar-sdk';
import { scanDeposits, send, call, addr, i128, u64, refId, server, sleep } from './lib.mjs';
import { BytesN } from './bytes.mjs';

// Contract error codes of deposit-hub that mean "this deposit will never be creditable": retrying is pointless.
const PERMANENT = [[/Contract, #1\)/, 'unknown id'], [/Contract, #2\)/, 'already credited']];

export async function runOnce({ hubId, operator, startLedger, cursorFile, tokenAllowlist }) {
  const cursor = cursorFile && fs.existsSync(cursorFile) ? fs.readFileSync(cursorFile, 'utf8').trim() : undefined;
  const scan = await scanDeposits(hubId, startLedger, cursor);
  const credited = [], failed = [], skipped = [];
  for (const d of scan.deposits) {
    if (tokenAllowlist && !tokenAllowlist.includes(d.token)) { skipped.push({ ...d, reason: 'token not allowlisted' }); continue; }
    try {
      const { hash } = await send(operator, call(hubId, 'credit', [
        u64(d.muxId), addr(d.token), i128(d.amount), BytesN(refId(d.eventId)),
      ]));
      credited.push({ ...d, creditTx: hash });
    } catch (e) {
      const perm = PERMANENT.find(([re]) => re.test(e.message));
      if (perm) { skipped.push({ ...d, reason: perm[1] }); console.error(`skip event ${d.eventId}: ${perm[1]}`); }
      else { failed.push({ ...d, error: String(e.message).slice(0, 140) }); console.error(`FAILED event ${d.eventId}, will retry next run: ${String(e.message).slice(0, 140)}`); }
    }
  }
  // Only move the cursor forward when nothing needs a retry, so a failed credit is never skipped.
  if (cursorFile && scan.cursor && failed.length === 0) fs.writeFileSync(cursorFile, scan.cursor);
  return { credited, failed, skipped, unattributed: scan.unattributed, malformed: scan.malformed };
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const hubId = process.env.HUB;
  if (!hubId || !process.env.OPERATOR_SECRET) {
    console.error('usage: HUB=C... OPERATOR_SECRET=S... [TOKENS=C...,C...] node indexer.mjs [--from-ledger N] [--loop]');
    process.exit(64);
  }
  const operator = Keypair.fromSecret(process.env.OPERATOR_SECRET);
  const tokenAllowlist = process.env.TOKENS ? process.env.TOKENS.split(',') : undefined;
  const i = process.argv.indexOf('--from-ledger');
  const startLedger = i > 0 ? Number(process.argv[i + 1]) : (await server.getLatestLedger()).sequence - 1000;
  const loop = process.argv.includes('--loop');
  do {
    const r = await runOnce({ hubId, operator, startLedger, cursorFile: `.indexer-cursor-${hubId}`, tokenAllowlist });
    console.log(`credited ${r.credited.length}, failed ${r.failed.length}, skipped ${r.skipped.length}, unattributed ${r.unattributed.length}, malformed ${r.malformed}`);
    if (loop) await sleep(5000);
  } while (loop);
}
