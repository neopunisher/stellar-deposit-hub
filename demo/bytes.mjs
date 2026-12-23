import { xdr } from '@stellar/stellar-sdk';
/** ScVal for a BytesN<32> argument. */
export const BytesN = (buf) => xdr.ScVal.scvBytes(Buffer.from(buf));
