# solana-margin

A Solana program that keeps one cross-margined account per user: collateral
in more than one token, perpetual positions, an initial margin check on
every action that adds risk, and liquidation below maintenance margin.

This is a personal project to learn on-chain Rust. It is not production
code, it has not been audited, and it is not deployed anywhere.

## What it does

An admin lists collateral tokens, each with a haircut, and markets, each
with an initial and a maintenance margin rate. A user opens a margin
account, deposits tokens into the program's vaults, and takes positions.

- Equity is realized profit and loss, plus each collateral at
  `amount * price * (1 - haircut)`, plus unrealized profit and loss on
  every position.
- `withdraw` and `fill` are refused if they leave equity below initial
  margin. A fill that only shrinks a position is always allowed.
- `liquidate` fails unless equity is below maintenance margin. It moves
  every position to the liquidator at the current price, and the
  liquidated account pays 1% of the notional moved. The liquidator must
  meet initial margin on what it ends up holding.
- `check_health` returns equity, initial and maintenance margin for any
  account.

There is no order book. `fill` trades against the price feed, which stands
in for a matching engine handing fills to the margin code.

## How it is built

`math.rs` is plain Rust with no Solana types: dollar values are `u64`
micro-dollars, sizes are in the asset's smallest unit, rates are basis
points. Every multiplication widens to 128 bits and narrows back with a
check, so a number that does not fit is an error and never wraps. Rounding
always goes against the account: what it owns rounds down, what it owes
rounds up.

The instructions are written with Anchor. What each one checks:

- The exchange, every margin account, every price feed and every vault is
  an address derived from the program's id, so none can be swapped for a
  look-alike.
- A margin account's address comes from its owner's key. `deposit`,
  `withdraw` and `fill` need that owner's signature.
- Vaults are token accounts whose authority is the exchange's derived
  address. Tokens leave only when the program signs for it, after the
  margin check has passed.
- A price feed must be the one the exchange lists for that asset, owned by
  this program, above zero, and no older than a set number of slots. A
  feed is only read for an asset the account holds.
- `liquidate` takes no permission from the account it liquidates. The
  account's own health is the check.

## Tests

```sh
cargo build-sbf     # Agave CLI 4.4.2. `anchor build` (Anchor CLI 1.2.2) also works
cargo test
```

The unit tests cover the arithmetic. The rest load the compiled program
into LiteSVM, an in-process Solana VM, so no validator runs. They cover a
healthy account, fills and withdrawals refused below initial margin to the
micro-dollar, liquidation refused above maintenance margin and allowed two
micro-dollars of price below it, a loss larger than the collateral, stale
and swapped price feeds, wrong vaults and signers, and sizes that overflow.

## Compute units

```sh
cargo test --test compute_units -- --nocapture
```

One run of each instruction on an account that holds both collaterals and
one position:

| Instruction     | First version | Stored vault address | Accounts read in place |
| --------------- | ------------: | -------------------: | ---------------------: |
| `deposit`       |        12,464 |               10,970 |                  9,156 |
| `withdraw`      |        15,304 |               13,811 |                 12,003 |
| `fill` (open)   |         9,836 |                9,924 |                  8,016 |
| `fill` (reduce) |         8,007 |                8,095 |                  6,187 |
| `check_health`  |         6,237 |                6,325 |                  5,575 |
| `liquidate`     |        13,776 |               13,864 |                 10,844 |
| `set_price`     |         6,112 |                6,200 |                  5,528 |

Checkpoints inside the handlers showed the margin arithmetic costs about
2,000 units and the token transfer about 1,800. Most of the rest went to
checking and decoding accounts before the handler ran, so both changes are
there.

1. `deposit` and `withdraw` derived the vault's address on every call. The
   address is now stored when the collateral is listed and compared. That
   removed one derivation, about 1,500 units. The exchange account grew by
   64 bytes, which cost every other instruction 88 units.
2. The exchange and margin accounts were decoded into copies and encoded
   back. They are now read and written in place. That took 650 to 3,000
   units off every instruction.

Instructions that create an account search for its address, and the cost
of that search depends on the key, so their numbers change from run to run
and are left out of the table.

## Out of scope

- Matching and an order book. Profit is a number on the account with no
  counterparty paying it, and cannot be withdrawn as tokens.
- A real price oracle. Prices are written by the admin key.
- Funding payments, fees on fills, and margin tiers by position size.
- Partial liquidation, an insurance fund and socialized losses. A loss
  larger than the collateral stays on the account as a debt.
- Selling collateral to cover a debt. The debt is held against it.
- Closing accounts, delisting, and changing rates after listing.
- Whoever calls `initialize` first becomes the admin.

## License

MIT
