// Operator indexer: reads token transfer events sent to the hub's muxed
// deposit addresses and posts them to the hub contract with `credit`.
// Usage: HUB=C... OPERATOR_SECRET=S... node indexer.mjs [--from-ledger N] [--loop]
import fs from 'node:fs';
import { Keypair } from '@stellar/stellar-sdk';
import { scanDeposits, send, call, addr, i128, u64, refId, server, sleep } from './lib.mjs';
import { BytesN } from './bytes.mjs';

export async function runOnce({ hubId, operator, startLedger, cursorFile }) {
  const cursor = cursorFile && fs.existsSync(cursorFile) ? fs.readFileSync(cursorFile, 'utf8').trim() : undefined;
  const scan = await scanDeposits(hubId, startLedger, cursor);
  const credited = [];
  for (const d of scan.deposits) {
    try {
      const { hash } = await send(operator, call(hubId, 'credit', [
        u64(d.muxId), addr(d.token), i128(d.amount), BytesN(refId(d.eventId)),
      ]));
      credited.push({ ...d, creditTx: hash });
    } catch (e) {
      // AlreadyCredited (re-scan) or UnknownId (id nobody registered) are expected; surface the rest.
      const code = /Contract, #2\)/.test(e.message) ? 'already credited' : /Contract, #1\)/.test(e.message) ? 'unknown id' : String(e.message).slice(0, 140);
      console.error(`skip event ${d.eventId}: ${code}`);
    }
  }
  if (cursorFile && scan.cursor) fs.writeFileSync(cursorFile, scan.cursor);
  return { credited, unattributed: scan.unattributed };
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const hubId = process.env.HUB;
  const operator = Keypair.fromSecret(process.env.OPERATOR_SECRET);
  const i = process.argv.indexOf('--from-ledger');
  const startLedger = i > 0 ? Number(process.argv[i + 1]) : (await server.getLatestLedger()).sequence - 1000;
  const loop = process.argv.includes('--loop');
  do {
    const r = await runOnce({ hubId, operator, startLedger, cursorFile: '.indexer-cursor' });
    console.log(`credited ${r.credited.length}, unattributed ${r.unattributed.length}`);
    if (loop) await sleep(5000);
  } while (loop);
}
