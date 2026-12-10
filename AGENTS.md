# Agent notes

## Autocorrect objective: aggressive and accurate

Type1 is a one-line keyboard. Users routinely type a full typo, so leaving the
typed token unchanged is normally a wrong token, not a safe outcome. Therefore:

- autocorrect should apply aggressively, not be withheld to protect precision;
- the applied word must be the most accurate possible;
- a missed correction and a wrong correction are both errors;
- clean-text false corrections are a guard, not the primary objective.

When changing autocorrection, optimise correct applies first, then reduce wrong
applies, and only then minimise clean-text false corrections. The detailed
specification starts with the same objective in `docs/AUTOCORRECT.md` §0.
