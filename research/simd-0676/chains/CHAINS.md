# The 183 chains

Each chain is a small Solana network of its own, built on a `Bank` of the engine from its first block on. An epoch has 32 slots unless the line says something else. "The feature" is SIMD-0676, and "account" means the account in which the stakes of an epoch are published. "Owner" is the address that the proposal names as the owner of these accounts.

`./run.sh` writes the output of a chain to a file with its number, and `ONLY="s003 o070" ./run.sh NAME` runs single ones.

## stakes: the ordinary cases

Written from the text before the three engines were begun. From s029 on, a snapshot is damaged in one place and loaded.

| | name in the program | what it does |
|---|---|---|
| s001 | plain, feature true | Twelve epochs with the feature on from the first block. 18 validators, one of each kind: odd commissions and reward histories, shared identities and BLS keys, missing and broken keys, too little money, no stake. |
| s002 | plain, feature false | The same chain without the feature. Nothing may be published. |
| s003 | turned on in epoch 0 | The feature is asked for in epoch 0 and is on from epoch 1, then ten more epochs. |
| s004 | turned on in epoch 1 | The same, one epoch later. |
| s005 | turned on in epoch 4 | The same, asked for in epoch 4. |
| s006 | epochs without blocks | Blocks only in epochs 0, 1, 2, 5, 6, 12 to 15, 30 and 31. What was skipped has no account, and a jump closes everything that has expired. |
| s007 | a first block late in the epoch | The first block of an epoch comes late, in the middle or close to the end, and some epochs are skipped. |
| s008 | money in front, rent free false | Somebody has paid to addresses before their epoch: 1 lamport, one less than needed, 500 SOL. Then transactions pay to the current, a future, an older and a closed address and to the owner's. |
| s009 | money in front, rent free true | The same with a rent of zero. |
| s010 | what transactions may do | Transactions that pay to the account, call the owner or the account as a program, lock the account for writing, and try to give it another owner. |
| s011 | two forks | Epoch 9 begins on two forks, one slot apart. Both publish it and close epoch 1, to which somebody has paid just before. |
| s012 | vote accounts change | Vote accounts change between two boundaries: commission, rewards, identity, BLS key, and a balance that gets too low or high enough. |
| s013 | another offset of the leader schedule: half an epoch | The leader schedule is fixed half an epoch ahead, not one epoch. The text forbids the feature there. |
| s014 | another offset of the leader schedule: two epochs | The same with two epochs. |
| s015 | another offset of the leader schedule: half an epoch, turned on later | Half an epoch again, but the feature is asked for later. |
| s016 | short epochs at the start | The first epochs are shorter and grow, which the text allows. The chain goes to epoch 12. |
| s017 | without Alpenglow | The feature without Alpenglow. The text forbids it. |
| s018 | one validator | Only one validator, up to epoch 10. |
| s019 | 1999 validators, equal stakes false | 1,999 validators with different stakes, one less than the limit of 2,000. |
| s020 | 2000 validators, equal stakes true | 2,000 validators, all but one with the same stake. |
| s021 | 2003 validators, equal stakes false | 2,003 validators with different stakes, three more than the limit. |
| s022 | 2003 validators, equal stakes true | 2,003 validators, all but one with the same stake, so the limit cuts through equal ones. |
| s023 | save and load in epoch 0 | A snapshot is saved in epoch 0 and loaded, then three more epochs. |
| s024 | save and load in epoch 1 | The same in epoch 1. |
| s025 | save and load in epoch 3 | The same in epoch 3. |
| s026 | save and load in epoch 9 | The same in epoch 9, when the first accounts are closed already. |
| s027 | save and load, turned on between | Saved and loaded three times: when the feature is asked for, in the epoch in which it's turned on, and two epochs later. |
| s028 | save and load after epochs without blocks | Saved in epoch 7 of a chain that had no blocks in epochs 3 to 5. |
| s029 | damaged: owner | A snapshot of epoch 4 in which one thing of the newest account is changed. Here: it belongs to the system program. |
| s030 | damaged: gone | The newest account is missing. |
| s031 | damaged: gone in the middle | The account of epoch 2 is missing. |
| s032 | damaged: executable | The account is marked as executable. |
| s033 | damaged: more money | 5 lamports more than needed. Anybody could have paid them, so this isn't damage. |
| s034 | damaged: less money | 5 lamports less than the rent asks for. |
| s035 | damaged: version | Version 2 in the header, not 1. |
| s036 | damaged: number of entries | The header counts one entry more than there are. |
| s037 | damaged: epoch | The header names the next epoch. |
| s038 | damaged: sum of stakes | The sum of all stakes is too high by 1. |
| s039 | damaged: zeros of the header | A byte in the header's padding isn't zero. |
| s040 | damaged: one byte more | One byte more at the end. |
| s041 | damaged: one entry less | The last entry is cut off. |
| s042 | damaged: order | The first two entries have changed places. |
| s043 | damaged: identity | Another identity in the first entry. |
| s044 | damaged: commission | Another commission. |
| s045 | damaged: signer index | Another signer index. |
| s046 | damaged: zeros of an entry | A byte in the padding of an entry isn't zero. |
| s047 | damaged: bls key | Another BLS key. |
| s048 | damaged: pending rewards | Another value in `pending_delegator_rewards`. |
| s049 | damaged: last reward | Another value in `previous_accumulated_lamports`. |
| s050 | damaged: collector | Another collector of the commission. |
| s051 | damaged: zeros at the end | The last byte of the entry, also padding, isn't zero. |
| s052 | damaged: a place on earth | The entry has a location, although the vote account has none. |
| s053 | damaged: an account too many | The account of the next epoch is there already. |

## open: unusual situations

Written when the first engines were there, mostly for places where the text says nothing or can be read in two ways. Many of them can't happen on mainnet.

| | name in the program | what it does |
|---|---|---|
| o001 | genesis: epoch 0 | The feature is on in slot 0. Three of six vote accounts aren't admitted: no BLS key, too little money, no stake. |
| o002 | genesis: stake that is not active yet | The stake of one validator isn't active yet in the first block. |
| o003 | genesis: balances around the minimum for the ticket | Vote accounts with exactly the money that the admission ticket needs, with 1 lamport less, and with enough only if what they owe their delegators is counted. |
| o004 | activation: the epoch itself | The feature is turned on at the start of epoch 3. Nothing before, one account more in each epoch, and the first one closed in epoch 11. |
| o005 | activation: over epochs without blocks | Asked for in epoch 2, and the next block is in epoch 6. |
| o006 | activation: together with Alpenglow | Alpenglow and this feature are turned on in the same block. |
| o007 | activation: together with the ticket | The admission ticket (SIMD-0357) and this feature are turned on in the same block. |
| o008 | activation: a feature account that says it is on since an earlier slot | The feature account, written by hand in epoch 3, claims to be active since an older slot. |
| o009 | needs: Alpenglow missing at genesis | The feature is on in the first block, and Alpenglow isn't. |
| o010 | needs: Alpenglow missing at the boundary | The feature is turned on later, without Alpenglow. |
| o011 | needs: the ticket missing at genesis | The feature is on in the first block, and the admission ticket isn't. |
| o012 | needs: the ticket missing at the boundary | The feature is turned on later, without the admission ticket. |
| o013 | needs: schedule offset half an epoch at genesis | On in the first block, with a leader schedule that is fixed half an epoch ahead. |
| o014 | needs: schedule offset half an epoch at the boundary | The same, turned on later. |
| o015 | needs: schedule offset two epochs at genesis | On in the first block, with a leader schedule that is fixed two epochs ahead. |
| o016 | needs: schedule offset two epochs at the boundary | The same, turned on later. |
| o017 | needs: short epochs at the start | The first epochs have 32, 64, 128 and then 256 slots. |
| o018 | needs: Alpenglow missing in a snapshot | A snapshot in which the feature is on and Alpenglow isn't. |
| o019 | needs: the ticket missing in a snapshot | A snapshot in which the feature is on and the admission ticket isn't. |
| o020 | needs: schedule offset half an epoch in a snapshot | A snapshot in which the feature is on and the leader schedule is fixed half an epoch ahead. |
| o021 | needs: schedule offset two epochs in a snapshot | The same with two epochs. |
| o022 | commission to an address: published at this boundary | A validator's commission goes to the address that is published at the same boundary. |
| o023 | block fees to an address: published at this boundary | Block fees go to an address, in the block that publishes it. |
| o024 | commission to an address: published later | The commission goes to the address of the next epoch. |
| o025 | block fees to an address: published later | Block fees go to the address of the next epoch. |
| o026 | commission to an address: there already | The commission goes to an account that was published some epochs ago. |
| o027 | block fees to an address: there already | Block fees go to such an account. |
| o028 | commission to an address: closed at this boundary | The commission goes to an account that is closed at the same boundary. |
| o029 | block fees to an address: closed at this boundary | Block fees go to an account, in the block that closes it. |
| o030 | commission to an address: the owner itself | The commission goes to the owner's own address. |
| o031 | block fees to an address: the owner itself | Block fees go to the owner's own address. |
| o032 | rent: falls at the boundary of the activation | The rent gets cheaper in the same block that publishes for the first time. |
| o033 | rent: falls and rises while accounts are there | The rent gets cheaper in epoch 2 and more expensive in epoch 4, while accounts are there. |
| o034 | rent: free | The rent is zero. Money lies at the address of epoch 2 before. |
| o035 | inflation: 0 SOL in the account that is closed | One account is closed and one is published, and the chain calculates the inflation of the same epoch. |
| o036 | inflation: 500 SOL in the account that is closed | The same, and the closed account had 500 SOL more in it, which are burned. |
| o037 | inflation: the activation with very expensive rent | The rent is so high that the money for the first account would change the inflation of this epoch, if it were counted. |
| o038 | set: nobody is admitted | From epoch 3 on no validator is admitted, because none has a BLS key. |
| o039 | set: nobody is admitted for one epoch only | No validator is admitted at one boundary, because all vote accounts have too little money. At the next one they have enough. |
| o040 | set: one BLS key for all, nobody can sign | All validators have the same BLS key, so nobody gets a signer index. |
| o041 | set: one identity for all, nobody can sign | All validators have the same identity, so nobody gets a signer index. |
| o042 | set: a BLS key that is no point | A BLS key that isn't a point of the curve. |
| o043 | set: a BLS key that is the point at infinity | A BLS key that is the point at infinity. |
| o044 | set: a BLS key of zeros | A BLS key of 48 zeros. |
| o045 | set: an identity shared with a BLS key that is no point | Two vote accounts with the same identity, and the BLS key of one of them is broken. |
| o046 | set: an identity and a key shared with one that is not admitted | Two vote accounts with the same identity and the same BLS key, and one of them isn't admitted. |
| o047 | set: the mark of the migration is the last reward entry | The last entry in the reward history is the mark that the migration to Alpenglow leaves there. |
| o048 | set: vote accounts in the old formats | Vote accounts in two older formats, which have no BLS key. |
| o049 | set: a vote account that is gone | A vote account disappears between two boundaries. |
| o050 | data: a commission that changes | Commission and collector change, and rewards are paid over four epochs. |
| o051 | data: rewards for delegators that are paid out at the same boundary | A vote account owes 7 SOL to its delegators, and they are paid at the same boundary. |
| o052 | before: an account of this owner at an epoch before the activation | The first block already has an account of this owner at the address of epoch 5, with 32 meaningless bytes. The feature comes in epoch 10. |
| o053 | before: an account of this owner, without data at an epoch before the activation | The same without data. |
| o054 | before: an account with money only at an epoch before the activation | The same with money only, owned by the system program. |
| o055 | before: an account of this owner at an epoch that comes later | The first block already has an account of this owner at the address of epoch 4, with 2,000 meaningless bytes. The feature is on from the beginning. |
| o056 | before: an account of this owner at an epoch without blocks, closed on time | An account of this owner with 32 meaningless bytes lies at the address of epoch 3, which has no blocks. There are blocks when it expires. |
| o057 | before: an account of this owner at an epoch without blocks, and no blocks when it expires | The same, and there are no blocks either when it expires: after epoch 2 the chain goes on in epoch 12. |
| o058 | before: an account of this owner at epoch 0 | The first block already has an account of this owner at the address of epoch 0, and publishes epoch 0 itself. |
| o059 | before: an account of another owner with data | An account of another program, with data and 7 SOL, lies at the address of epoch 3. |
| o060 | before: accounts of this owner at addresses that are no epoch | Accounts of this owner at four addresses that look similar but belong to no epoch. Nothing may touch them. |
| o061 | before: the right account is there already, executable | The first block already has exactly the right account for epoch 3, but marked as executable. |
| o062 | before: the right account is there already, with another rent epoch | The same, but with another value in its field rent_epoch. |
| o063 | before: the right account is there already, with both | The same with both. |
| o064 | before: money at the addresses, less and more than needed | 1 lamport lies at the address of epoch 1, 500 SOL at that of epoch 2, and 2 SOL at the owner's. |
| o065 | gap: epochs without blocks | Blocks only in epochs 0, 1, 2, 5, 6, 13, 14, 40 and 41. |
| o066 | forks: an epoch that begins twice | Epoch 9 begins on two forks. Both publish it and close epoch 1, then both go on to epoch 10. |
| o067 | snapshot: in epoch 0 | A snapshot in epoch 0. |
| o068 | snapshot: in the activation epoch | A snapshot in the epoch in which the feature was turned on: the manifest has the stakes of older epochs, and there are no accounts for them. |
| o069 | snapshot: an account of this owner from before the activation | A snapshot with an account of this owner at the address of an epoch before the feature was on. |
| o070 | snapshot: an account is missing, the oldest | A snapshot in epoch 9 without the account of epoch 2, the oldest one of the eight. |
| o071 | snapshot: an account with another stake in it, the oldest | The same snapshot, and the account of epoch 2 has a stake and a sum that are too high by 1. All its other bytes are right. |
| o072 | snapshot: an account is missing, the third oldest | Without the account of epoch 4. |
| o073 | snapshot: an account with another stake in it, the third oldest | A wrong stake in the account of epoch 4. |
| o074 | snapshot: an account is missing, the fourth oldest | Without the account of epoch 5. |
| o075 | snapshot: an account with another stake in it, the fourth oldest | A wrong stake in the account of epoch 5. |
| o076 | snapshot: an account is missing, the newest | Without the account of epoch 9, the newest one. |
| o077 | snapshot: an account with another stake in it, the newest | A wrong stake in the account of epoch 9. |
| o078 | snapshot: an old account of which only 32 bytes are right | The account of epoch 3 has only its header left. |
| o079 | snapshot: an old account of another owner | At the address of epoch 3 lies an ordinary account with 3 SOL. |
| o080 | snapshot: an expired account was left | A snapshot in epoch 10 that still has an account for epoch 1, which was closed. |
| o081 | snapshot: an account of an epoch that comes later | A snapshot in epoch 4 that has an account for epoch 5 already. |
| o082 | snapshot: more money and less money than needed | An account with 5 lamports more than needed, and then another one with 5 less. |
| o083 | snapshot: in the epoch right after a gap | No blocks in epochs 3 and 4, and a snapshot in epoch 5. Without the feature the engine refuses it, too. |
| o084 | snapshot: one epoch later | The same one epoch later. |
| o085 | snapshot: an account of an epoch without blocks | The same as o084, with an account for epoch 4, which had no blocks. |
| o086 | snapshot: an old account of an epoch without blocks | No blocks in epochs 3 and 4, and a snapshot in epoch 9 with an account for epoch 3. |
| o087 | snapshot: money at the address of an epoch without blocks | The same as o084, with 1 SOL at the address of epoch 4. |
| o088 | snapshot: a manifest without stakes, for the epoch now | A snapshot in epoch 9. Its manifest lacks the stakes for epoch 9, and the account of epoch 8 has them. |
| o089 | snapshot: a manifest without stakes, for the next epoch | The manifest lacks the stakes for epoch 10. |
| o090 | snapshot: a manifest without stakes, the oldest one | The manifest lacks the stakes for epoch 6, the oldest ones in it. |
| o091 | snapshot: a manifest with another value for the sum of all stakes, epoch 9 | One bit is wrong in the manifest, in the sum of all stakes for epoch 9. |
| o092 | snapshot: a manifest with another value for the sum of all stakes, epoch 10 | The same for epoch 10. |
| o093 | snapshot: a manifest with another value for the stake of an identity, epoch 9 | One bit is wrong in the stake of an identity for epoch 9. |
| o094 | snapshot: a manifest with another value for the stake of an identity, epoch 10 | The same for epoch 10. |
| o095 | snapshot: a manifest with another value for the voter of a vote account, epoch 9 | One bit is wrong in who may vote for a vote account in epoch 9. The published accounts don't have this. |
| o096 | snapshot: a manifest with another value for the voter of a vote account, epoch 10 | The same for epoch 10. |
| o097 | snapshot: loaded with a limit for its slots, an account missing false | A snapshot is loaded with Agave's option that limits the number of slots, here to more than there are. |
| o098 | snapshot: loaded with a limit for its slots, an account missing true | The same, and the account of epoch 8 is missing. |
| o099 | snapshot: of a chain that was set forward by hand | A chain is set forward from epoch 2 to epoch 6 in one step, as some tools do it, then saved and loaded. |
| o100 | snapshot: reduced to what a few blocks need | Agave's tool that makes a snapshot smaller has thrown away what a few blocks don't need. |
| o101 | snapshot: a second one on top of the first, with accounts closed between | A full snapshot in epoch 3 and an incremental one in epoch 10 on top of it. Accounts were closed between them. |
| o102 | snapshot: while rewards are paid | A snapshot in the first block of an epoch, while the rewards are being paid. |
| o103 | snapshot, long epochs: nothing wrong | Epochs of 432,000 slots, as on mainnet, with a few blocks in each and 310 in the last one. A snapshot in epoch 9. |
| o104 | snapshot, long epochs: the account of 2 is missing in epoch 9 | The same without the account of epoch 2. |
| o105 | snapshot, long epochs: the account of 3 is missing in epoch 9 | Without the account of epoch 3. |
| o106 | snapshot, long epochs: the account of 4 is missing in epoch 9 | Without the account of epoch 4. |
| o107 | snapshot, long epochs: the account of 5 is missing in epoch 9 | Without the account of epoch 5. |
| o108 | snapshot, long epochs: the account of 6 is missing in epoch 9 | Without the account of epoch 6. |
| o109 | snapshot, long epochs: the account of 7 is missing in epoch 9 | Without the account of epoch 7. |
| o110 | snapshot, long epochs: the account of 8 is missing in epoch 9 | Without the account of epoch 8. |
| o111 | snapshot, long epochs: the account of 9 is missing in epoch 9 | Without the account of epoch 9. |
| o112 | snapshot, long epochs: a skipped epoch has no account | Epochs of 432,000 slots, and epoch 4 had no blocks. |
| o113 | snapshot: a manifest without stakes in epoch 0, for the epoch now | A snapshot in epoch 0. Its manifest lacks the stakes for epoch 0, and no account has them. |
| o114 | snapshot: a manifest without stakes in the activation epoch, for the epoch now | A snapshot in the epoch in which the feature was turned on. The manifest lacks the stakes for this epoch, and no account has them. |
| o115 | snapshot: a manifest without stakes in the activation epoch, for the next epoch | The same, but the stakes for the next epoch are missing. The account of this epoch has them. |
| o116 | snapshot: a manifest without stakes one epoch after the activation, for the epoch before | One epoch later, the manifest lacks the stakes for the epoch before, and no account has them. |
| o117 | snapshot: a manifest without one identity, epoch 9 | One identity is missing in the manifest's list for epoch 9. |
| o118 | snapshot: a manifest without one identity, epoch 10 | The same for epoch 10. |
| o119 | snapshot: a manifest without any identity, epoch 9 | All identities are missing in the list for epoch 9. |
| o120 | snapshot: a manifest without any identity, epoch 10 | The same for epoch 10. |
| o121 | snapshot: a manifest with an identity that lacks its vote account, epoch 9 | One identity in the list for epoch 9 has lost its vote account. |
| o122 | snapshot: a manifest with an identity that lacks its vote account, epoch 10 | The same for epoch 10. |
| o123 | before: the right account is there already, with too little money | The first block already has the right data for epoch 3, with only 5 lamports. |
| o124 | before: the right account is there already, with more money than needed | The same with 3 SOL. |
| o125 | commission to two addresses: one published and one closed at this boundary | At one boundary the commission of one validator goes to the address that is published, and that of another one to the address that is closed. |
| o126 | transactions: money for every kind of address in the first block | Transactions pay 1 SOL to each kind of address, in the block that publishes and closes and in the next one. |
| o127 | snapshot: saved and loaded four times in a row, nothing wrong | Saved and loaded twice, then a new epoch, then twice again. |
| o128 | snapshot: saved and loaded four times in a row, nothing wrong, one epoch after a gap | The same, beginning one epoch after epochs without blocks. |
| o129 | snapshot: saved and loaded four times in a row, the first time without the oldest stakes | The same, and the first manifest lacks the stakes for epoch 6. |
| o130 | snapshot: a loaded chain and one that never was loaded | Two chains with the same blocks, of which one was saved and loaded. Eight epochs later they have to have the same hash. |
