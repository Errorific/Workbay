---
title: Generate bay names from random words
date: 2026-12-15
status: accepted
references:
  - ../design/bays.md
  - 2026-11-18-name-bays-by-their-directory.md
  - 2026-11-02-implement-bay-in-rust.md
superseded_by: null
---

# Generate bay names from random words

## Context

`bay create` required a slug, so creating a bay quickly meant inventing a name
first. A generated name still has to be recognizable in `bay list`, compact
enough to type, and unique among the live bays.

The exact numbers first considered, three to seven letters per word and at most
18 characters overall, were arbitrary. What matters is that a slug never becomes
too long to recognize at a glance, that its three words are distinct, and that
it collides with no live bay. Maintaining a curated word list in the repository
would be ongoing work, and generating a slug under the total length limit needed
a custom selector.

## Options Considered

### Maintain a word list and selector in the repository

- Pros: complete control over the vocabulary, word lengths, and total length.
- Cons: the list needs provenance, licensing, curation, and maintenance, and the
  total length cap needs a selector that leaves room for the remaining words.

### Use petname's generator with its default word lists

- Pros: the least code, and petname generates readable adverb-adjective-noun
  names whose source lists share no words, so the three words are distinct.
- Cons: its default medium word lists can produce slugs up to 36 characters,
  which is longer than is comfortable for a bay name.

### Use petname's small word lists filtered by word length

- Pros: petname maintains the curated English lists, the repository carries no
  word list, and petname's generator produces readable three-word names with
  distinct words automatically. Keeping words of 3 to 7 lowercase ASCII letters
  caps a generated slug at 23 characters and leaves roughly 12.8 million
  combinations.
- Cons: petname and rand become dependencies, the English lists can change on an
  upgrade, and the cap is per word rather than a total length cap.

## Decision

`bay create` takes an optional slug. When it is omitted, `bay create` generates
one from three random words joined by hyphens using the `petname` crate's small
English word lists, filtered to words of 3 to 7 lowercase ASCII letters. The
generated slug is always distinct across its three words and is at most 23
characters.

A generated slug is unique among the live paths in the workbays root. Creation
still creates the directory exclusively, so an existing bay, stray directory, or
file at that path makes creation generate another name and retry, up to 32
attempts. Archived bays are not consulted, since the archive date prevents a
collision with a live slug. A supplied slug keeps the existing validation and
existing-path error.

## Consequences

- A bay can be created without inventing a name, and the human and JSON outputs
  report the generated slug.
- There is no word list or selection algorithm in the repository, at the cost of
  the `petname` and `rand` dependencies.
- A generated name can reach 23 characters rather than 18. Tightening it means
  changing the word length filter rather than changing a selector.
- Distinctness and the generated word shape depend on petname's lists, so tests
  pin the overlap and length assumptions.
- Reusing the name of a once-archived bay is allowed, which matches uniqueness
  being a live-bay concern.
