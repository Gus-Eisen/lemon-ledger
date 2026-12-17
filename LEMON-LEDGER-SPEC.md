# Lemon Ledger: v1 Product and Technical Spec

Status: draft v1.1, December 16, 2026 (v1.1 adds 2 to 6 partners and a build roadmap). Written by Will for Gus.
Scope of this document: a first-version design for a new RAMP-stack app. No code has been written and no repository exists yet.

Conventions used below:
- **[Verified]** means it comes from a RAMP repo or spec listed in section 2.
- **[Proposed]** means a design choice for Lemon Ledger that still needs building or confirming.
- **[Open]** means it depends on something we have not verified. These are collected in section 17.

Terminology: "partners" means everyone on a ledger. "The other partners" of a version means every partner except its author.

---

## 1. Summary

Lemon Ledger is a shared ledger for a small partnership. The partners join one ledger by AirName, log sales, expenses and payouts, approve each other's entries, and always see one running number: who owes whom, and how much.

It replaces the current routine of texting expense screenshots, checking payment history, and keeping the record spread across messages. Every entry is signed by the person who added it and approved by every other partner, so all partners hold the same record and no one can quietly change it.

v1 supports 2 to 6 partners. The first use case has two. It is built as a new app on the same pinned RAMP stack as Coconut Calendar, so it does not touch Orange or the other existing apps.

## 2. Sources and what they establish

Read on December 16, 2026: public GitHub READMEs (raw.githubusercontent.com), plus local reference copies on the box of the Coconut AIR contract spec, the Coconut Cargo.toml, and the chk 2da2ba1 and pelican_ui sources.

| Source | What it establishes |
| --- | --- |
| ramp-stack/fig-files README (and a local source copy at commit f21447a, Dec 2, 2026) | Fig Files is "a native, AIR-backed file manager built by adapting Orange's Rust / Cargo Piston application skeleton"; its UI is declared through CHK's app, page, form, display and theme APIs. Items are shared with contacts or by invite link, and "Everyone who joins gets read and write access to the same item." On links: "Links do not expire and existing access cannot be revoked." One AIR contract, `SharedSpace`, "holds one canonical shared tree, mutable file bytes, membership, and conflicting versions". "AIR authenticates every change. Only active participants can write or invite others." Pending local changes show right away, but being queued locally is not confirmation of delivery. Offline updates are saved for retry. "Ramp supplies encrypted transport, local caching, and the persisted app identity." "The local cache is not separately encrypted by Fig Files." "AIR may retain earlier encrypted history; this is not secure erasure." Identities are per app ("Orange and Fig Files normally have different app-local identities"). There is no account, identity recovery or cross-device pairing. Imports are limited to 8 MiB each; a shared item also has app-level caps (128 entries and saved conflicts, 32 MiB total, 32 folder levels). When concurrent edits conflict, both versions are kept as saved conflicts instead of one overwriting the other. |
| ramp-stack/orange README | Orange uses "published Ramp 3.0.4" and "pinned Git revisions" of CHK 2.0.0, Pelican UI 3.0.0 and PTSD 0.2.0. "Use local Cargo overrides for related development and keep those overrides out of release manifests." `cargo piston deploy testflight` builds and uploads, and "Increase `package.version` before each new binary upload". Minimum iOS 17.0. |
| ramp-stack/chk | The README on master describes CHK's newer "Activity / Get / Value" API. The pinned chk commit 2da2ba1 ("Pin current frontend releases for standalone CHK builds") instead provides `App`, `Root`, `Display`, `Form`, `FormItem`, `PageType` and `Action`. Its README says sibling checkouts are optional and overrides should stay out of release manifests. |
| chk 2da2ba1 source (local copy) | `FormItem` includes Text, Number (with `NumberVariant::Currency` and `Date`), Enum (a choice list), Search (pick people), ScanQR and Avatar. `Display` includes Table, DataList, List, Currency, QRCode, Cta and Actions. `PageType` includes Root, Display, Form, Edit, Review, Success and Photo. `Action` includes PickPhoto, Share, Copy and Paste. CHK has its own AIR types, including `Profile` for contacts and a `ChatRoom` that can carry photos. |
| pelican_ui (pinned rev 4522d29, local copy) | `Photo` is stored as JPEG. `Photo::from_image` scales it to a longest side of 1600 px at quality 82. |
| Coconut Calendar AIR contract spec (Dec 10, 2026 copy) | "AIR signs every message with the sender's key"; the signer is `metadata.signer`. Contracts check the sender's role in `apply`. "anyone who has an AIR instance's `Location` has its key and can read everything in it". Sharing an instance uses `Instance::share(name)`, which delivers its `Location` to the other `Name` through AIR's `Inbox`; "AIR has no accept step". air 4.0.1 / ramp2 3.0.4 have no way to revoke access or rotate a key. A `Name` is only a public key, and AIR does not provide display names. |
| Coconut Calendar Cargo.toml (local copy) | `ramp = {package = "ramp2", version = "3.0.4"}` and `chk = {version = "2.0.0", git = "https://github.com/ramp-stack/chk", rev = "2da2ba12e6973c17ffa7d8e70dc218d342552fdf"}`, with no `[patch]` or path overrides. Its lockfile resolves ramp2 3.0.4 and chk 2da2ba1. |

## 3. First use case

Two partners run a small online business together.
- The agreed default split is 80/20: Partner A 80%, Gus 20%.
- Partner A receives the sales and sends Gus his cut after every sale.
- When Gus pays a business expense, he texts Partner A a screenshot of it. Most expenses are split 80/20, but small expenses are sometimes split 50/50.
- Today the record is spread across texts, screenshots and payment history, and neither partner has one place that shows where things stand.

What Lemon Ledger changes:
- **Sales.** Partner A logs a sale, and the app works out Gus's 20%. When Partner A sends the cut, it is marked paid. That usually happens right away, so logging a sale and marking the cut sent can be done in one step. Any cut not yet sent stays visible as unpaid.
- **Expenses.** Instead of texting a screenshot, Gus logs the expense with the receipt photo attached. Partner A approves it, and Partner A's share goes into the balance.
- **One running number.** Sale cuts and expense shares are netted into a single balance, such as "Partner A owes Gus $X", with every entry signed and approved behind it.
- **Records.** A CSV export is available for taxes or an accountant.

## 4. Goals and non-goals for v1

Goals:
- One shared, signed record for a ledger of 2 to 6 partners.
- Fast logging of a sale together with its payout.
- Expenses with a receipt photo, approved by the other partners.
- A per-entry split, because not every entry follows the default.
- Balances between each pair of partners, a suggested settle-up list, and lists of unpaid cuts and entries waiting for approval.
- CSV export.

Non-goals for v1 are listed in section 15. In short: no bitcoin settlement, no automatic imports, no more than six partners, no removing partners, and no currency other than USD.

## 5. Concepts

- **Ledger.** A small group of 2 to 6 partners with a name, a currency (USD) and a default split: one share per partner, adding up to 100%. Each ledger is one shared AIR instance [Proposed].
- **Partner.** A member of the ledger, identified by their Lemon Ledger AirName. Each partner has a share in the default split.
- **Entry.** A sale, an expense or a payout. Each entry has one or more versions: the first is the original, and each edit adds a new one.
- **Version.** One signed snapshot of an entry's fields. Versions are never overwritten.
- **Decision.** A signed approval or dispute from a partner, about one specific version of an entry.
- **Split.** How an entry's amount is divided between the partners: the ledger default, equal shares, or custom.
- **Status.** Worked out from the current version and the decisions on it. One of Pending, Approved, Disputed, Voided or Conflict.

## 6. Entry types

| Type | Meaning | Fields specific to it |
| --- | --- | --- |
| Sale (income) | Money received by the business, received by one partner. | Received by |
| Expense | Money paid for the business by one partner. | Paid by; optional receipt photo |
| Payout (settlement) | Money one partner sent one other partner to settle what is owed, such as Gus's cut of a sale. | From; To (two different partners); optional link to the sale it settles |

Fields on every entry:
- Amount, in whole cents, greater than zero.
- Currency: USD in v1.
- Date the sale, expense or payout happened. The author picks it; it defaults to today.
- Note (optional text).
- Split (section 7).
- Author and time, taken from AIR's signed metadata rather than typed in by the author.

Rules [Proposed]:
- A payout is not split. It moves money from one specific partner to another specific partner.
- A payout can optionally link to one sale. A payout with no link is a general settlement.
- Entries are never deleted. To cancel an entry, a partner proposes a void (section 9), and the other partners approve it.

## 7. Splits

Each entry stores its split as one of:
- **Default**: the ledger's default split (80/20 in the first use case).
- **Equal**: the same share for every partner (50/50 with two partners).
- **Custom**: a percentage for each partner, adding up to exactly 100%. A partner can be given 0%.

Rules [Proposed]:
- Percentages are stored as whole basis points (hundredths of a percent) that add up to exactly 10,000.
- The entry stores which option was chosen. An entry set to Default uses the default split in effect on the entry's date (section 10 covers how the default changes, including when a partner joins). Changing the default split needs every partner to agree, and the history records when it changed.
- Equal splits cover the partners who were on the ledger on the entry's date.
- Shares are worked out in cents. Each partner's share is rounded down to the cent, and leftover cents go one at a time to the partners with the largest shares, ties broken by the order partners joined the ledger. The shares always add up to the full amount.
- The form shows each partner's dollar share before saving, so everyone sees the same numbers.

## 8. Balance

Balances are always computed from the ledger's records and never stored as their own values, so every partner computes the same numbers from the same data.

Only **Approved** entries count. Pending, disputed, voided and conflicted entries are left out and listed separately. If an approved entry has a newer version waiting for approval, the last approved version counts until the new one is approved.

### 8.1 Pairwise balances

For each approved entry [Proposed]:
- **Sale received by R.** R owes every other partner P their split share of the sale.
- **Expense paid by R.** Every other partner P owes R their split share of the expense.
- **Payout from X to Y.** X's debt to Y goes down by the payout amount. If X owed Y less than that, Y now owes X the difference.

These are netted into one signed amount for each pair of partners. Each partner sees the pairs that involve them, from their own side: "You owe Partner A $12.00", "Partner C owes you $30.00", or "Settled with Partner B". A partner can also open the full list of every pair.

With two partners there is only one pair, so the ledger still reads as one number: "Partner A owes Gus $X", "Gus owes Partner A $X", or "Settled".

### 8.2 Suggested settle-up

The app also suggests a short list of payments that would settle everyone, using greedy netting [Proposed]:
1. Work out each partner's net position: what they are owed minus what they owe, across all pairs. The positions add up to zero.
2. Repeat until every position is zero: take the partner who owes the most and the partner who is owed the most, and suggest a payment from the first to the second for the smaller of the two amounts. Update both positions.
3. Ties are broken deterministically, by the order partners joined the ledger and then by AirName, so every device shows the same list.

Greedy netting gives at most one payment fewer than the number of partners with a nonzero position. It is not always the absolute minimum, but it is simple and predictable. The list is only a suggestion: each line has a **Record payout** action that opens Log payout pre-filled. With two partners it matches the single balance.

### 8.3 Worked example (two partners, illustrative amounts)

1. Sale of $100.00 received by Partner A, default split. Gus's share is $20.00, so Partner A owes Gus $20.00.
2. Payout of $20.00 from Partner A to Gus, linked to that sale. Balance: $0.00.
3. Expense of $50.00 paid by Gus, default split. Partner A's share is $40.00, so Partner A owes Gus $40.00.
4. Expense of $10.00 paid by Gus, split equally. Partner A's share is $5.00, so Partner A owes Gus $45.00.

### 8.4 Also on the Ledger home screen

- **Unpaid sale cuts**: approved sales where, for at least one partner, the linked payouts to that partner add up to less than their share.
- **Waiting for approval**: entries and new versions waiting for your approval, and your own still waiting on others (showing who hasn't approved yet).
- **Disputed**: the number of disputed entries.

## 9. Approval, disputes, edits and history

Each decision applies to one specific version of an entry.

Status of an entry version [Proposed]:
- **Pending**: at least one of the other partners (everyone except the version's author) has not decided yet, and nobody has disputed it.
- **Approved**: every other partner has approved this version.
- **Disputed**: at least one other partner has disputed this version. One dispute is enough, even if everyone else approved.
- **Voided**: a void version that every other partner approved.
- **Conflict**: two or more versions were each based on the same earlier version (section 12).

Rules:
- The author of a version does not approve it; every other partner does. The author's signature counts as their agreement.
- A disputed entry stays in the ledger, flagged, with the reason for the dispute. It is never deleted.
- A partner can change their decision on a version, for example withdraw a dispute and approve. The latest decision from each partner counts, and every decision stays in the history.
- An **edit** adds a new version holding the full set of fields and pointing to the version it was based on. Earlier versions stay readable under History. The new version needs approval from everyone except its author, which includes the original author if someone else made the edit.
- After a dispute, any partner can add a corrected version. The dispute stays in the history.
- **Void**: a partner adds a version marked as void. Like any other version, it needs approval from every other partner. A payout recorded by mistake is voided the same way.
- **Approve all**: the Waiting for approval list has an Approve all action. It approves every version currently waiting on you, after a confirmation showing the count and total.

Sales shortcut [Proposed]: the Log sale form has a **Cut sent now** switch, on by default. Saving with it on creates the sale plus one linked payout from the receiver to each other partner for that partner's share. All of it happens in one step and is signed by the receiver. Partners with a 0% share get no payout. Each recipient's approval of their payout confirms the cut arrived. In the first use case this is one sale and one payout from Partner A to Gus.

## 10. Ledger settings and membership

- **Create ledger**: the name, the default split (a share for each partner, adding up to 100%), and who usually receives sales (the default "Received by"). The creator is the first partner; the others join by invite.
- **Invite partner**: pick a saved contact, or add one by pasting or scanning their AirName, then share the ledger instance with them. Coconut's spec describes sharing as sending the instance's location to the other AirName through AIR's inbox [Verified for Coconut's use of ramp2]. Whether Lemon Ledger should also offer invite links, as Fig Files does, is [Open]. Fig Files warns that anyone with a link can read and edit, that links do not expire, and that link access cannot be revoked [Verified].
- **Joining**: the invited person sees the ledger invitation in Lemon Ledger and joins it. Because AIR has no accept step [Verified from the Coconut spec], the app decides how to present an incoming ledger before the user joins [Open, minor].
- **Size**: 2 to 6 partners. Entries can't be approved until at least two partners are on the ledger.
- **Change default split**: one partner proposes it and every other partner approves. It is stored as a settings change with history, and applies to Default entries dated on or after its effective date.
- **Display names**: partners set names for the ledger's members, stored in the ledger, because AIR does not provide display names [Verified from the Coconut spec].

### 10.1 Adding a partner after the ledger is in use [Proposed]

- Any partner can propose adding someone. The proposal includes the new default split (one share per partner, including the new one) and an effective date.
- Every existing partner must approve. Until then, the proposed person is not a partner and their records are rejected.
- Once approved, the new default split is a settings change effective from the join date. Default and Equal entries dated before the join date keep the old split, so the new partner has no share in them, unless an entry gives the new partner a share explicitly with a Custom split.
- Entries dated before the join date don't need the new partner's approval. Entries dated on or after it do.
- The new partner can read the ledger's full history, since all of it is in the shared instance.

### 10.2 Removing a partner (out of scope)

Removing a partner is not supported. AIR cannot revoke access or rotate an instance key [Verified], so a removed partner could still read everything. The workaround is to **freeze the ledger and start a new one**: every partner approves freezing it, after which no new entries are accepted and the final balances are shown. The remaining partners then start a new ledger, and the app can carry each pair's final balance over as an opening entry [Proposed]. Freeze ledger is scheduled in the roadmap (section 21, step 5).

## 11. AIR data model (sketch)

This is a sketch, not an API. The names are placeholders.

### 11.1 Contracts

| Contract | Shared? | Contents |
| --- | --- | --- |
| `Ledger` | Yes. One instance per ledger, shared with the partners. | Ledger name, currency, partner list with join dates, settings changes, membership proposals, all entry versions, all decisions. |
| `Receipt` | Yes. Either in the ledger's instance or in a separate instance that the entry points to [Open]. | One receipt photo (JPEG), plus the entry and version it belongs to. |
| CHK `Profile` | No, private. | Saved contacts, as Fig Files stores them in CHK's private `Profile` contracts [Verified]. |
| `LocalPrefs` | No, private. | Local UI state, such as which entries you have already looked at. |

If receipts live in the ledger instance, anyone who can read the ledger can read its receipts, which is what the partners want. Whether large photos should go in separate instances is [Open].

### 11.2 Records inside `Ledger`

Every record is append-only. Nothing is edited in place or removed.

- `LedgerCreated { name, currency, default_split: [(Name, basis_points)], sales_received_by }`. The creator is the first partner; the other names in the default split are invited partners who become partners when they join [Open, see question 4].
- `ProposeMember { name, new_default_split, effective_date }` and `MemberDecision { proposal, decision }`, for adding a partner later (section 10.1).
- `FreezeLedger` and `FreezeDecision`, for freezing a ledger (section 10.2).
- `MemberName { member: Name, display_name }`
- `SettingsChange { default_split, effective_date, base_change }`
- `SettingsDecision { change, decision: Approve or Dispute, reason }`
- `EntryVersion { entry_id, version_id, base_version, kind: Sale, Expense or Payout, amount_cents, currency, date, note, split, paid_or_received_by, payout_from, payout_to, settles_sale, receipt, void }`
- `Decision { entry_id, version_id, decision: Approve or Dispute, reason }`

The author and time of each record come from AIR's signed metadata (`metadata.signer` and the message timestamp). That AIR provides the signer is [Verified].

### 11.3 Who can write what

The contract checks the signer each time it applies a record, the same way Coconut checks roles [Verified as the pattern Coconut uses].

| Record | Accepted from |
| --- | --- |
| `LedgerCreated` | The creator of the instance. |
| `MemberName` | Any partner [Proposed]. |
| `EntryVersion`, first version | Any partner. |
| `EntryVersion`, edit or void | Any partner. The new version needs approval from every partner except its own author [Proposed]. |
| `Decision` | Any partner other than the author of that version. If a partner decides twice on the same version, the later decision sets the status, and both stay in the history. |
| `Receipt` | Any partner. |
| `SettingsChange`, `SettingsDecision` | Any partner. A settings change takes effect only when every other partner approves. |
| `ProposeMember`, `MemberDecision` | Any partner. The new member is added only when every existing partner approves. |
| Any record, once the ledger is frozen | Rejected. |
| Any record | Rejected if the signer is not a partner. |

How the contract learns that an invited AirName has become a partner is [Open]. A ledger holds at most 6 partners; a record that would add a seventh is rejected.

### 11.4 Derived state

Each device works out statuses, balances, unpaid cuts and history from the records, in a fixed order, so every partner gets the same result. The order follows the base-version links first. Whether AIR metadata can serve as a reliable tiebreaker across devices is [Open].

## 12. Conflict handling

Records are append-only, so partners adding different entries at the same time never conflict. Both entries are kept.

Conflicts can happen when:
- **Two or more partners edit the same entry from the same version.** All the new versions are kept. The entry shows **Conflict** with the versions side by side, and only its last approved version counts toward the balance. Any partner resolves it by adding a new version based on all of them (picking one, or merging them), and the other partners approve that version. Fig Files likewise keeps conflicting versions instead of overwriting [Verified].
- **Two partners propose a default split change, or a new member, at the same time.** Handled the same way.
- **One partner approves a version while another edits it.** The approval stays attached to the version it approved. The edit becomes the current version and is pending.

Offline: changes made offline are saved locally and sent when the connection returns, as Fig Files describes [Verified for Fig Files]. The UI marks entries that are not yet confirmed as synced, since saving locally does not confirm that the other partners have received them [Verified wording from Fig Files].

## 13. Screens (CHK-style)

Built with the roots, pages, forms and displays of the pinned CHK (section 2). Screen names are proposals.

Root tabs:
1. **Ledger**: the home screen.
2. **Partners**: members, shares, invites and display names.
3. **Profile**: CHK's profile and "My AirName" (Copy, Display QR Code), as Fig Files uses them [Verified that CHK provides these in Fig Files].

Pages:
- **Ledger home** (Root display): your balance with each other partner (a single headline with two partners, such as "Partner A owes Gus $X"), unpaid sale cuts, items waiting for approval, the disputed count, and recent entries. Bumpers: **Log sale** and **Log expense**. Other actions: Log payout, Settle up, All entries, Export CSV, Ledger settings.
- **No ledger yet**: Create ledger, or Join a ledger by pasting or scanning an invite.
- **Log sale** (Form, then Review, then Success): amount, date, received by, split (Default / Equal / Custom), note, and the **Cut sent now** switch.
- **Log expense** (Form, then Review, then Success): amount, date, paid by, split, note, and a receipt photo (take or pick).
- **Log payout** (Form): amount, date, from, to (two different partners), optional linked sale, note.
- **Settle up** (Display): every pair's balance and the suggested settle-up list (section 8.2), each line with Record payout.
- **Entries** (List): all entries, newest first, with filters by type and status.
- **Entry detail** (Display): the fields, the split and each partner's share, a receipt thumbnail, status, author, and each other partner's decision. Actions: **Approve**, **Dispute**, **Edit**, **Void**, **History**, and **Mark cut sent** (on an approved sale whose cut is unpaid).
- **Receipt** (Photo page): the full-size receipt.
- **Dispute** (Form): the reason.
- **History** (List): every version and decision, with who made it and when.
- **Conflict** (Display): both versions side by side, with Resolve.
- **Waiting for approval** (List), with **Approve all**.
- **Partners** (List and detail): members, shares and join dates, Invite partner (proposes a new member once entries exist), Show my QR code.
- **Ledger settings** (Display and Edit): name, default split (propose a change), currency (USD, fixed in v1), Export CSV.
- **Export CSV**: creates the file and hands it to the system share sheet, as Fig Files does for file export [Verified].

## 14. CSV export

One row per entry, for the version currently in effect. An "Include history" option adds rows for earlier versions [Proposed].

Columns: `entry_id, version, type, status, date, amount, currency, paid_or_received_by, payout_from, payout_to, settles_sale, split_type, one share column per partner (named by display name), author, created_at, approved_by (all approvers), approved_at (time of the last approval), disputed_by, dispute_reason, note, has_receipt`.

Amounts are in dollars with two decimals. Names are the ledger display names. Receipt images are not included in the v1 export.

## 15. Out of scope for v1

- Bitcoin settle-up through Orange.
- Automatic import of sales, for example from a store's webhook.
- More than six partners.
- Currencies other than USD, and currency conversion.
- More than one receipt per entry, and PDF receipts.
- Recurring entries, categories, budgets, reports and charts.
- Removing a partner or revoking access. The workaround is to freeze the ledger and start a new one (section 10.2).
- Several devices per person, and identity recovery.
- Push notifications, unless the stack provides them without extra work [Open].
- Syncing with accounting software.

## 16. Later phases

1. **Bitcoin settle-up through Orange.** Pay the balance in bitcoin and record the payout automatically. This is not in v1 because Orange is on hold while its dependencies are cleaned up. It also needs a supported way for one app to hand off to another [Open].
2. **Automatic sale import**, for example from a store's webhook or export, creating sale entries for the partners to approve. A webhook needs some server or service to receive it, which does not fit the no-app-server model directly. How this would work is [Open].
3. **Larger ledgers** beyond six partners, possibly with approval thresholds (such as a majority) instead of everyone.
4. **Multiple currencies.**
5. **Read-only access for an accountant**, if AIR can support it. Once someone holds an instance's key they can read everything in it [Verified], so read-only would have to be enforced some other way.

## 17. Open questions for the RAMP devs

1. **Receipt size.** What is the largest record or message AIR accepts in ramp2 3.0.4? Fig Files' 8 MiB file limit and 32 MiB shared-item limit are app-level constants; is there an AIR limit behind them? Can a 1600 px JPEG receipt (pelican_ui's `Photo`) safely go in the ledger instance?
2. **Receipt storage.** Should receipts live in the ledger instance, or in separate instances that entries point to? Is there a recommended pattern for attachments?
3. **Approvals and permissions.** Can an AIR contract enforce "every other partner must approve before an entry counts", given that approvals are app-level rules checked in `apply`? Does AIR offer any roles or write permissions beyond checking the signer?
4. **Membership.** How should the ledger contract learn that an invited AirName is a partner, and that a later-added partner was approved? Does AIR keep a membership list for an instance?
5. **Invites.** Should Lemon Ledger invite by AirName only (through AIR's inbox), or also support invite links? Links for a new app would need a page on therampstack.com, like Fig Files has. How should an incoming ledger be shown before the user joins, given that AIR has no accept step?
6. **Ordering.** Does AIR give all members the same order of messages, so the app can decide which version is current, detect conflicts, and compute identical balances and settle-up lists?
7. **Revocation.** Is there still no way to remove a member or rotate an instance key? (The Coconut spec says nothing exists in air 4.0.1 / ramp2 3.0.4.)
8. **Display names.** Is there now a source of display names, or should the app store them itself?
9. **CHK version.** Is chk 2da2ba1 the right base for a new app, given the December 14 rewrite on chk master? Which CHK photo-picking path should a form use for receipts?
10. **Notifications.** Can a new app get push notifications when an entry is waiting for approval, as Orange does for chats?
11. **Local storage.** Is the local cache encrypted at rest on the device? Fig Files says its local cache is not separately encrypted.
12. **Multiple devices.** Is using one identity on two devices still unsupported?
13. **Cross-app identity.** Lemon Ledger will have its own app-local identity, as Fig Files does compared with Orange. Is sharing an identity between apps planned?
14. **Automatic import.** Is there a RAMP-supported way for an outside service to add signed records to a ledger?
15. **iOS launch.** Coconut needed a local ramp-winit fix and an Info.plist scene manifest change to launch on iOS 27. Will a new app need the same until those fixes land upstream?
16. **Instance growth.** A ledger only grows (append-only versions and decisions from up to 6 partners). Is there a practical limit on instance size or message count, and a recommended way to snapshot or archive?

## 18. Privacy and security notes

- Ledger data lives in a signed, encrypted AIR instance that only the partners can read and write, with no app server [Verified as the RAMP model described in the sources].
- Every record is signed by its author, so no partner can make a record look like it came from another [Verified].
- Anyone holding the instance's location can read everything in it, including receipts [Verified]. Treat invites as sensitive.
- Access cannot be revoked [Verified]. Fig Files notes that link access cannot be revoked or expired either [Verified]. v1 avoids link invites unless the devs recommend them.
- History is kept: voided entries and old versions remain. AIR may also keep earlier encrypted history after a deletion [Verified for Fig Files].
- The local cache may not be separately encrypted [Verified for Fig Files; Open for Lemon Ledger]. In practice the device lock is the protection.
- Receipts can contain personal or payment details. The app should not put them anywhere outside the ledger except through an export the user starts.
- The CSV export is plain text and leaves the app through the share sheet. Where it goes is up to the user.
- A partner added later can read the ledger's full history. A removed partner would keep their access, which is why removal is not supported (section 10.2).
- The balances are a record the partners agree on. The app does not check that money actually moved.

## 19. Dependencies

Pin to the same stack as Coconut Calendar:
- `ramp2` 3.0.4 from crates.io.
- `chk` 2.0.0 from git, rev `2da2ba12e6973c17ffa7d8e70dc218d342552fdf`. Do not use chk's December 14, 2026 rewrite on master.
- pelican_ui, prism and the other crates come in through those pins, as they do for Coconut.

Rules:
- Use pinned versions only. No `[patch]` sections and no `path = "../"` sibling overrides in the committed manifest or in a committed `.cargo/config.toml`, so a fresh clone builds without sibling checkouts. Several existing RAMP apps depend on local sibling folders today and cannot be built from a fresh clone.
- Commit `Cargo.lock`.
- Build and ship with cargo-piston, including `cargo piston deploy testflight`, as the Orange README documents.
- Bundle ID: **org.ramp.lemonledger** (suggestion).

## 20. Assumptions

- A ledger has 2 to 6 partners, each using Lemon Ledger on their own device. The first use case has two.
- One partner receives the sales (Partner A in the first use case), but the app lets any partner be the receiver.
- Sale cuts are usually settled soon after each sale, but the app does not require it.
- USD only, with amounts in cents.
- Approvals are an agreement between the partners that the app's rules enforce. Apart from signatures, nothing cryptographic enforces them.
## 21. Build roadmap

Each step is sized for one coding-agent run. Every step ends with `cargo clippy --all-targets` clean and release builds for macOS and iOS, followed by a hand-test by Gus. No tests are added, per the team's practice.

1. **Skeleton and core ledger.** Project skeleton on the pinned stack (section 19), modeled on Coconut Calendar's layout. The `Ledger` AIR contract with the records in section 11.2 for creating a ledger, entry versions, decisions and settings. Derived state: statuses, splits, pairwise balances. Screens: No ledger yet / Create ledger, Ledger home with balances, Log sale (with Cut sent now), Log expense (no receipt yet), Log payout, Entries, Entry detail with Approve and Edit, and Waiting for approval with Approve all. Runs on macOS desktop and builds for iOS. Other partners can't join until step 2, so cross-partner approval is hand-tested then.
2. **Invites and joining by AirName.** Show my AirName and QR code, add a partner by paste or scan, share the ledger instance, join an incoming ledger, display names, and adding a partner after entries exist (section 10.1).
3. **Receipts.** Take or pick a photo on Log expense, store it (per the answers to questions 1 and 2), a thumbnail on Entry detail, and the full-size Receipt page.
4. **Disputes, voids, history and conflicts.** Dispute with a reason, change a decision, the void flow, the History page, and the Conflict page with resolve.
5. **Settle up.** The suggested settle-up list (section 8.2) with Record payout, the Unpaid sale cuts list, and Freeze ledger (section 10.2).
6. **CSV export.** Build the CSV (section 14) and hand it to the share sheet.
7. **Polish.** Empty states, wording, sync-pending markers, app icon and branding, Info.plist, and TestFlight setup.

