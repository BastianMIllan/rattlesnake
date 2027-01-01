//! Real footers of blocks: a certificate with the votes for the slot eight slots before, and one that makes the last block final, both signed with the
//! keys of the validators. The engine checks the signatures, writes the rewards into the vote accounts, and for that it uses the signer indices of the
//! epochs of these slots.

use {
    crate::{
        Chance,
        chain::{Chain, key},
        text,
    },
    agave_votor_messages::{
        consensus_message::Block,
        migration::MigrationStatus,
        reward_certificate::{NUM_SLOTS_FOR_REWARD, NotarRewardCertificate, SkipRewardCertificate},
        vote::Vote,
        wire::get_vote_payload_to_sign,
    },
    bitvec::vec::BitVec,
    solana_bls_signatures::{Keypair as BlsKeypair, Signature, SignatureCompressed, SignatureProjective},
    solana_clock::Slot,
    solana_entry::block_component::{
        BlockFinalizationCert, BlockFooterV1, BlockHeaderV1, BlockMarkerV1, VersionedBlockHeader, VersionedBlockMarker, VotesAggregate,
    },
    solana_hash::Hash,
    solana_pubkey::Pubkey,
    solana_runtime::{block_component_processor::BlockComponentProcessor, installed_scheduler_pool::BankWithScheduler},
    solana_signer_store::encode_base2,
    std::{
        collections::{HashMap, HashSet},
        sync::OnceLock,
    },
};

const SHRED_VERSION: u16 = 7;

/// The secret keys of `chain::bls`
fn keys() -> &'static HashMap<[u8; 48], BlsKeypair> {
    static KEYS: OnceLock<HashMap<[u8; 48], BlsKeypair>> = OnceLock::new();
    KEYS.get_or_init(|| {
        (0..40)
            .chain(1_001..1_060)
            .map(|number: u64| {
                let pair = BlsKeypair::derive(solana_sha256_hasher::hashv(&[b"bls", &number.to_le_bytes()]).as_ref()).unwrap();
                (pair.public.to_bytes_compressed(), pair)
            })
            .collect()
    })
}

impl Chain {
    /// The same vote of some signers of the epoch of `slot`, as a footer has it
    fn sign(&self, slot: Slot, vote: Vote, signers: &HashSet<usize>) -> (SignatureCompressed, Vec<u8>) {
        let stakes = self.bank.epoch_stakes_from_slot(slot).unwrap();
        let list = stakes.bls_pubkey_to_rank_map();
        let message = get_vote_payload_to_sign(vote, SHRED_VERSION);
        let mut signature = SignatureProjective::identity();
        let mut bits = BitVec::repeat(false, list.len());
        for rank in signers {
            let vote = list.get_pubkey_stake_entry(*rank).unwrap().vote_account_pubkey;
            let account = stakes.stakes().vote_accounts().get(&vote).unwrap();
            let pair = &keys()[&account.vote_state_view().bls_pubkey_compressed().unwrap()];
            let own: Signature = pair.sign(&message).into();
            signature.aggregate_with(std::iter::once(&own)).unwrap();
            bits.set(*rank, true);
        }
        (Signature::from(signature).try_into().unwrap(), encode_base2(&bits).unwrap())
    }
    /// About `percent` of the signers of the epoch of `slot`, without those whose key we don't have, and their part of the stake in percent
    fn signers(&self, slot: Slot, chance: &mut Chance, percent: u64) -> (HashSet<usize>, u64) {
        let Some(stakes) = self.bank.epoch_stakes_from_slot(slot) else { return Default::default() };
        let accounts = stakes.stakes().vote_accounts().as_ref();
        let rows: Vec<_> = accounts.iter().filter_map(|(vote, (stake, account))| Some((*stake, text::state(vote, account.account())?))).collect();
        // without any signer the engine has no list and panics when it is asked for
        if text::signer_indices(&rows).iter().all(|index| *index == u16::MAX) {
            return Default::default();
        }
        let list = stakes.bls_pubkey_to_rank_map();
        let has_key = |rank: usize| {
            let vote = list.get_pubkey_stake_entry(rank).unwrap().vote_account_pubkey;
            let account = stakes.stakes().vote_accounts().get(&vote).unwrap();
            keys().contains_key(&account.vote_state_view().bls_pubkey_compressed().unwrap())
        };
        let signers: HashSet<_> = (0..list.len()).filter(|rank| has_key(*rank) && chance.below(100) < percent).collect();
        let stake: u128 = signers.iter().map(|rank| u128::from(list.get_pubkey_stake_entry(*rank).unwrap().stake.get().get())).sum();
        (signers, (stake * 100 / u128::from(stakes.total_stake().max(1))) as u64)
    }
    /// The footer of the current block, after all of its transactions. Returns how many votes are in it.
    pub fn footer(&mut self, chance: &mut Chance, percent: u64) -> usize {
        let parent = self.bank.parent().expect("not in the genesis");
        let slot = self.bank.slot();
        let mut footer = BlockFooterV1 {
            bank_hash: Hash::default(),
            block_producer_time_nanos: 0,
            block_user_agent: vec![],
            block_final_cert: None,
            skip_reward_cert: None,
            notar_reward_cert: None,
        };
        let mut count = 0;
        if let Some(voted) = slot.checked_sub(NUM_SLOTS_FOR_REWARD).filter(|voted| *voted > 0) {
            // some have voted for the block, the others for no block
            let (mut all, _) = self.signers(voted, chance, percent);
            let skipped: HashSet<_> = all.iter().copied().filter(|rank| rank % 4 == 3).collect();
            all.retain(|rank| !skipped.contains(rank));
            count += all.len() + skipped.len();
            if !skipped.is_empty() {
                let (signature, bits) = self.sign(voted, Vote::new_skip_vote(voted), &skipped);
                footer.skip_reward_cert = Some(SkipRewardCertificate::try_new(voted, signature, bits).unwrap());
            }
            if !all.is_empty() {
                let block_id = Default::default();
                let (signature, bits) = self.sign(voted, Vote::new_notarization_vote(Block { slot: voted, block_id }), &all);
                footer.notar_reward_cert = Some(NotarRewardCertificate::try_new(voted, block_id, signature, bits).unwrap());
            }
        }
        if parent.slot() > 0 {
            let block = Block { slot: parent.slot(), block_id: Default::default() };
            let (signers, stake) = self.signers(block.slot, chance, percent);
            // final at once with 80 %, in two rounds with 60 %
            let votes = |vote| {
                let (signature, bits) = self.sign(block.slot, vote, &signers);
                VotesAggregate::new(signature, bits)
            };
            let (last, first) = match stake {
                81.. => (Some(votes(Vote::new_notarization_vote(block))), None),
                61.. => (Some(votes(Vote::new_finalization_vote(block.slot))), Some(votes(Vote::new_notarization_vote(block)))),
                _ => (None, None),
            };
            if let Some(final_aggregate) = last {
                count += signers.len();
                footer.block_final_cert = Some(BlockFinalizationCert { slot: block.slot, block_id: block.block_id, final_aggregate, notar_aggregate: first });
            }
        }
        let time = parent.get_nanosecond_clock().unwrap_or_else(|| self.bank.clock().unix_timestamp * 1_000_000_000);
        footer.block_producer_time_nanos = time as u64 + 200_000_000;
        let header = BlockHeaderV1 { parent_slot: parent.slot(), parent_block_id: Default::default() };
        let mut processor = BlockComponentProcessor::default();
        let bank = BankWithScheduler::new_without_scheduler(self.bank.clone());
        let status = MigrationStatus::post_migration_status();
        for marker in [
            VersionedBlockMarker::new(BlockMarkerV1::new_block_header(VersionedBlockHeader::V1(header))),
            VersionedBlockMarker::from_block_footer(footer),
        ] {
            processor
                .on_marker(&bank, parent.clone(), SHRED_VERSION, marker, false, None, &status, &mut Default::default())
                .unwrap_or_else(|error| panic!("slot {slot}: {error:?}"));
        }
        count
    }
    /// All credits that the votes of this validator have earned
    pub fn earned(&self, number: u64) -> u64 {
        let vote: Pubkey = key("vote", number);
        let account = self.bank.get_vote_account(&vote).unwrap();
        account.vote_state_view().epoch_credits_iter().last().map_or(0, |last| last.credits())
    }
}
