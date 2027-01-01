# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# kinds.py WINDOW RECORD : how the transactions of a made-up window end, by their name without numbers
import collections, re, struct, sys
from pathlib import Path
IE = 'GenericError InvalidArgument InvalidInstructionData InvalidAccountData AccountDataTooSmall InsufficientFunds IncorrectProgramId MissingRequiredSignature AccountAlreadyInitialized UninitializedAccount UnbalancedInstruction ModifiedProgramId ExternalAccountLamportSpend ExternalAccountDataModified ReadonlyLamportChange ReadonlyDataModified DuplicateAccountIndex ExecutableModified RentEpochModified NotEnoughAccountKeys AccountDataSizeChanged AccountNotExecutable AccountBorrowFailed AccountBorrowOutstanding DuplicateAccountOutOfSync Custom InvalidError ExecutableDataModified ExecutableLamportChange ExecutableAccountNotRentExempt UnsupportedProgramId CallDepth MissingAccount ReentrancyNotAllowed MaxSeedLengthExceeded InvalidSeeds InvalidRealloc ComputationalBudgetExceeded PrivilegeEscalation ProgramEnvironmentSetupFailure ProgramFailedToComplete ProgramFailedToCompile Immutable IncorrectAuthority BorshIoError AccountNotRentExempt InvalidAccountOwner ArithmeticOverflow UnsupportedSysvar IllegalOwner MaxAccountsDataAllocationsExceeded MaxAccountsExceeded MaxInstructionTraceLengthExceeded BuiltinProgramsMustConsumeComputeUnits'.split()
def end(r):
    """the result of a transaction in words: the bytes of a `TransactionError`"""
    if not r[0]: return 'ok'
    k = struct.unpack_from('<I', r, 1)[0]
    if k != 8: return 'transaction error %d' % k
    e = struct.unpack_from('<I', r, 6)[0]; return IE[e] if e < len(IE) else 'instruction error %d' % e
def names(window): return [l.split(' ', 1)[1] for l in (Path(window) / 'names.txt').read_text().splitlines()]
if __name__ == '__main__':
    what, b = names(sys.argv[1]), Path(sys.argv[2]).read_bytes(); at = len(b) - 72 * len(what); assert at % 96 == 0
    t = collections.defaultdict(collections.Counter)
    for i, x in enumerate(what): t[re.sub(r' \d+', '', x)][end(b[at + 72 * i:at + 72 * i + 72])] += 1
    for k in sorted(t): print('%-40s %4d' % (k, sum(t[k].values())), dict(t[k].most_common(6)))
